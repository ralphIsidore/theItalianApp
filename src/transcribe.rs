//! Whisper on the phone: listens to a song or a video and writes down the
//! Italian words, with times. For songs with no lyrics anywhere, and videos
//! with no subtitles.
//!
//! * Model: Whisper Base or Small (Settings → AI models → Transcription),
//!   OpenAI's Whisper as ONNX (onnx-community), MIT licence.
//! * Sound: the file is read with symphonia (mp3, m4a/aac, mp4, mkv, flac,
//!   ogg, wav), mixed to mono and resampled to 16 kHz, 30 seconds at a time,
//!   so a long film never sits in memory whole.
//! * Each 30 s piece: log-mel spectrogram → encoder → greedy decoding in
//!   Italian with timestamps → subtitle lines.
//! * One job at a time, on its own thread. It keeps going if you leave the
//!   page, and saves the result itself: a video gets subtitles
//!   (videos::save_pasted), a song gets timed lyrics (songs::save_lyrics).
//!   Then the words reach the Vault the usual way.
//!
//! Needs in Cargo.toml: `symphonia = { version = "0.5", features = ["all"] }`
//! (MPL-2.0: fine for a paid app).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use dioxus::prelude::*;
use icons::{Download, Ear};

use crate::components::*;
use crate::state::{use_settings, ModelKind};
use crate::videos::Cue;

// ---------- the job ----------

/// What's being written down, and how far along.
#[derive(Clone, PartialEq, Debug)]
pub struct Progress {
    /// the song or video id
    pub id: String,
    pub done_sec: f64,
    pub total_sec: f64,
    pub state: JobState,
}

#[derive(Clone, PartialEq, Debug)]
pub enum JobState {
    Running,
    /// how many lines it wrote
    Done(usize),
    Failed(String),
}

impl Progress {
    pub fn percent(&self) -> u32 {
        if self.total_sec > 0.0 {
            ((self.done_sec / self.total_sec) * 100.0).clamp(0.0, 99.0) as u32
        } else {
            0
        }
    }
}

static PROGRESS: Mutex<Option<Progress>> = Mutex::new(None);

pub fn progress() -> Option<Progress> {
    PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_progress(p: Option<Progress>) {
    *PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) = p;
}

/// Where the result goes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Song,
    Video,
}

/// The chosen Whisper's folder, if all its files are on the phone.
pub fn model_ready(model_id: &str) -> Option<PathBuf> {
    let dir = crate::models::model_dir(model_id)?;
    crate::downloads::is_downloaded(ModelKind::Transcription, model_id, &dir).then_some(dir)
}

/// Start writing down `path` (a song or video file). One job at a time.
pub fn start(target: Target, id: &str, path: &str, model: PathBuf) -> Result<(), &'static str> {
    if progress().is_some_and(|p| p.state == JobState::Running) {
        return Err("busy");
    }
    set_progress(Some(Progress { id: id.to_string(), done_sec: 0.0, total_sec: 0.0, state: JobState::Running }));
    let (id, path) = (id.to_string(), path.to_string());
    std::thread::spawn(move || {
        let report = |done: f64, total: f64| {
            if let Some(p) = PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                p.done_sec = done;
                p.total_sec = total;
            }
        };
        let result = transcribe_file(Path::new(&path), &model, report).and_then(|cues| save(target, &id, &cues).map(|_| cues.len()));
        let state = match result {
            Ok(n) => JobState::Done(n),
            Err(e) => JobState::Failed(e),
        };
        if let Some(p) = PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            p.state = state;
        }
    });
    Ok(())
}

fn save(target: Target, id: &str, cues: &[Cue]) -> Result<(), String> {
    if cues.is_empty() {
        return Err("no words heard".into());
    }
    match target {
        Target::Video => videos_save(id, &to_srt(cues)),
        Target::Song => {
            let lines = cues.iter().map(|c| crate::songs::Line { ms: Some(c.start_ms), text: c.text.clone() }).collect();
            crate::songs::save_lyrics(id, &crate::songs::Lyrics { lines, source: "whisper".into() })
        }
    }
}

fn videos_save(id: &str, srt: &str) -> Result<(), String> {
    crate::videos::save_pasted(id, srt).map(|_| ())
}

/// Cues as an .srt file.
pub fn to_srt(cues: &[Cue]) -> String {
    fn stamp(ms: u32) -> String {
        format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
    }
    let mut out = String::new();
    for (i, c) in cues.iter().enumerate() {
        out.push_str(&format!("{}\n{} --> {}\n{}\n\n", i + 1, stamp(c.start_ms), stamp(c.end_ms.max(c.start_ms + 500)), c.text));
    }
    out
}

// ---------- on screen ----------

/// "Listen and write the words" for a song or video with none: gets the
/// model if needed, then shows the job's progress. `on_done` runs when this
/// item's words are saved.
#[component]
pub fn ListenForWords(target: Target, id: String, path: String, on_done: EventHandler<()>) -> Element {
    let theme = use_theme();
    let settings = use_settings();
    let model_id = settings.read().models.get(ModelKind::Transcription).model_id.clone();
    let mut now = use_signal(progress);
    let mut told = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);

    // follow the job once a second
    let watch_id = id.clone();
    use_hook(move || {
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<()>();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if tx.unbounded_send(()).is_err() {
                break;
            }
        });
        spawn(async move {
            use futures_util::StreamExt;
            while rx.next().await.is_some() {
                let p = progress();
                if let Some(Progress { id, state: JobState::Done(_), .. }) = &p {
                    if *id == watch_id && !*told.peek() {
                        told.set(true);
                        on_done.call(());
                    }
                }
                if *now.peek() != p {
                    now.set(p);
                }
            }
        });
    });

    let ready = model_ready(&model_id);
    let mine = now().filter(|p| p.id == id);
    let other_running = now().is_some_and(|p| p.id != id && p.state == JobState::Running);
    let what = match target {
        Target::Song => theme.t("Whisper can listen to the song and write the lyrics down, with their times."),
        Target::Video => theme.t("Whisper can listen to the video and write Italian subtitles. A long episode takes a few minutes; you can leave this page."),
    };

    let start_id = id.clone();
    let start_path = path.clone();
    // what this cost (shop.rs); handed back if Whisper fails
    let mut paid_for = use_signal(|| 0u32);
    let begin = move |paid: u32| {
        paid_for.set(paid);
        let started = match model_ready(&model_id) {
            Some(dir) => {
                problem.set(None);
                told.set(false);
                start(target, &start_id, &start_path, dir).is_ok()
            }
            None => false,
        };
        if !started {
            crate::shop::refund(crate::shop::Item::Whisper, paid);
            paid_for.set(0);
            problem.set(Some(theme.t("Whisper is busy with something else. Try again when it's done.").to_string()));
        }
        now.set(progress());
    };
    let refund_id = id.clone();
    use_effect(move || {
        if let Some(Progress { id: pid, state: JobState::Failed(_), .. }) = now() {
            if pid == refund_id && *paid_for.peek() > 0 {
                crate::shop::refund(crate::shop::Item::Whisper, *paid_for.peek());
                paid_for.set(0);
            }
        }
    });

    let status: Option<String> = match &mine {
        Some(Progress { state: JobState::Running, .. }) => {
            let p = mine.as_ref().map(Progress::percent).unwrap_or(0);
            Some(theme.t("Listening… {p}%").replace("{p}", &p.to_string()))
        }
        Some(Progress { state: JobState::Done(n), .. }) => Some(theme.t("Done: {n} lines written.").replace("{n}", &n.to_string())),
        Some(Progress { state: JobState::Failed(e), .. }) => Some(theme.t("Whisper couldn't finish: {e}").replace("{e}", e)),
        None => None,
    };
    let running = mine.as_ref().is_some_and(|p| p.state == JobState::Running);
    let bar = mine.as_ref().map(|p| format!("width: {}%", p.percent())).unwrap_or_default();

    rsx! {
        div {
            class: format!(
                "flex flex-col gap-2 rounded-2xl p-4 border text-left {} {}",
                theme.surface(),
                theme.line(),
            ),
            div { class: "flex items-center gap-2",
                Ear { class: "size-5 text-purple-400" }
                span { class: "font-bold", {theme.t("Listen and write the words")} }
            }
            p { class: format!("text-sm {}", theme.muted()), "{what}" }
            if let Some(line) = status {
                p { class: "text-sm font-semibold", "{line}" }
            }
            if running {
                div { class: format!("h-1.5 rounded-full overflow-hidden {}", theme.deep()),
                    div {
                        class: "h-full bg-purple-500 transition-all",
                        style: bar,
                    }
                }
            }
            if let Some(p) = problem() {
                p { class: "text-sm text-red-400", "{p}" }
            }
            if ready.is_none() {
                Button {
                    label: theme.t("Get Whisper"),
                    icon: rsx! {
                        Download { class: "size-4" }
                    },
                    tone: Tone::Purple,
                    full_width: true,
                    onclick: move |_| crate::downloads::open_settings_at(ModelKind::Transcription),
                }
            } else if !running {
                crate::shop::PayButton {
                    item: crate::shop::Item::Whisper,
                    label: theme.t("Start listening"),
                    tone: Tone::Purple,
                    disabled: other_running,
                    on_paid: begin,
                }
            }
        }
    }
}

// ---------- reading the sound ----------

/// The file, 30 seconds at a time, as 16 kHz mono; `each(window, start_sec,
/// total_sec)`. Stops early if `each` returns false.
fn read_windows(path: &Path, mut each: impl FnMut(&[f32], f64, f64) -> bool) -> Result<(), String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = std::fs::File::open(path).map_err(|e| format!("can't open the file: {e}"))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, stream, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("can't read this kind of file: {e}"))?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.sample_rate.is_some())
        .ok_or("no sound in this file")?;
    let track_id = track.id;
    let rate = track.codec_params.sample_rate.unwrap_or(44_100);
    let total_sec = track.codec_params.n_frames.map(|n| n as f64 / rate as f64).unwrap_or(0.0);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("can't decode this sound: {e}"))?;

    let window_len = rate as usize * WINDOW_SEC;
    let mut window: Vec<f32> = Vec::with_capacity(window_len);
    let mut start_sec = 0.0;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(_)) | Err(Error::ResetRequired) => break,
            Err(e) => return Err(format!("reading stopped: {e}")),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(format!("decoding stopped: {e}")),
        };
        let spec = *decoded.spec();
        let channels = spec.channels.count().max(1);
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        for frame in buf.samples().chunks(channels) {
            window.push(frame.iter().sum::<f32>() / channels as f32);
            if window.len() == window_len {
                let piece = resample(&window, rate, SAMPLE_RATE);
                if !each(&piece, start_sec, total_sec) {
                    return Ok(());
                }
                window.clear();
                start_sec += WINDOW_SEC as f64;
            }
        }
    }
    if window.len() > rate as usize / 2 {
        let piece = resample(&window, rate, SAMPLE_RATE);
        each(&piece, start_sec, total_sec);
    }
    Ok(())
}

/// Linear resampling: plenty for speech recognition.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let out_len = (input.len() as u64 * to as u64 / from as u64) as usize;
    let step = from as f64 / to as f64;
    (0..out_len)
        .map(|i| {
            let x = i as f64 * step;
            let a = x.floor() as usize;
            let t = (x - a as f64) as f32;
            let s0 = input[a.min(input.len() - 1)];
            let s1 = input[(a + 1).min(input.len() - 1)];
            s0 + (s1 - s0) * t
        })
        .collect()
}

// ---------- Whisper's ears: the log-mel spectrogram ----------

pub const SAMPLE_RATE: u32 = 16_000;
const WINDOW_SEC: usize = 30;
const N_FFT: usize = 400;
const HOP: usize = 160;
const N_MELS: usize = 80;
const FRAMES: usize = 3000;
const BINS: usize = N_FFT / 2 + 1;

fn hz_to_mel(hz: f64) -> f64 {
    // Slaney: linear below 1 kHz, log above (librosa's default, as Whisper)
    let f_sp = 200.0 / 3.0;
    let min_log_hz = 1000.0;
    let min_log_mel = min_log_hz / f_sp;
    let logstep = (6.4f64).ln() / 27.0;
    if hz >= min_log_hz {
        min_log_mel + (hz / min_log_hz).ln() / logstep
    } else {
        hz / f_sp
    }
}

fn mel_to_hz(mel: f64) -> f64 {
    let f_sp = 200.0 / 3.0;
    let min_log_hz = 1000.0;
    let min_log_mel = min_log_hz / f_sp;
    let logstep = (6.4f64).ln() / 27.0;
    if mel >= min_log_mel {
        min_log_hz * (logstep * (mel - min_log_mel)).exp()
    } else {
        f_sp * mel
    }
}

/// 80 × 201 triangle filters, Slaney-normalised.
fn mel_filters() -> Vec<f32> {
    let fft_freqs: Vec<f64> = (0..BINS).map(|k| k as f64 * SAMPLE_RATE as f64 / N_FFT as f64).collect();
    let (lo, hi) = (hz_to_mel(0.0), hz_to_mel(SAMPLE_RATE as f64 / 2.0));
    let points: Vec<f64> = (0..N_MELS + 2).map(|i| mel_to_hz(lo + (hi - lo) * i as f64 / (N_MELS + 1) as f64)).collect();
    let mut w = vec![0f32; N_MELS * BINS];
    for m in 0..N_MELS {
        let (left, centre, right) = (points[m], points[m + 1], points[m + 2]);
        let norm = 2.0 / (right - left);
        for (k, &f) in fft_freqs.iter().enumerate() {
            let up = (f - left) / (centre - left);
            let down = (right - f) / (right - centre);
            w[m * BINS + k] = (up.min(down).max(0.0) * norm) as f32;
        }
    }
    w
}

/// Whisper's input for up to 30 s of 16 kHz sound: 80 × 3000, row by row.
pub fn log_mel(samples: &[f32]) -> Vec<f32> {
    let n = SAMPLE_RATE as usize * WINDOW_SEC;
    let mut audio = samples[..samples.len().min(n)].to_vec();
    audio.resize(n, 0.0);
    // centre the frames: reflect N_FFT/2 at both ends
    let half = N_FFT / 2;
    let mut padded = Vec::with_capacity(n + N_FFT);
    padded.extend((1..=half).rev().map(|i| audio[i]));
    padded.extend_from_slice(&audio);
    padded.extend((0..half).map(|i| audio[n - 2 - i]));

    let window: Vec<f32> = (0..N_FFT).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N_FFT as f32).cos()).collect();
    let mut cos = vec![0f32; BINS * N_FFT];
    let mut sin = vec![0f32; BINS * N_FFT];
    for k in 0..BINS {
        for t in 0..N_FFT {
            let a = 2.0 * std::f64::consts::PI * (k * t % N_FFT) as f64 / N_FFT as f64;
            cos[k * N_FFT + t] = a.cos() as f32;
            sin[k * N_FFT + t] = a.sin() as f32;
        }
    }
    let filters = mel_filters();
    let mut mel = vec![0f32; N_MELS * FRAMES];
    let mut frame = vec![0f32; N_FFT];
    let mut power = vec![0f32; BINS];
    for f in 0..FRAMES {
        let start = f * HOP;
        for t in 0..N_FFT {
            frame[t] = padded[start + t] * window[t];
        }
        if frame.iter().all(|&x| x == 0.0) {
            power.iter_mut().for_each(|p| *p = 0.0);
        } else {
            for k in 0..BINS {
                let (c, s) = (&cos[k * N_FFT..(k + 1) * N_FFT], &sin[k * N_FFT..(k + 1) * N_FFT]);
                let (mut re, mut im) = (0f32, 0f32);
                for t in 0..N_FFT {
                    re += frame[t] * c[t];
                    im -= frame[t] * s[t];
                }
                power[k] = re * re + im * im;
            }
        }
        for m in 0..N_MELS {
            let row = &filters[m * BINS..(m + 1) * BINS];
            let e: f32 = row.iter().zip(&power).map(|(w, p)| w * p).sum();
            mel[m * FRAMES + f] = e.max(1e-10).log10();
        }
    }
    let top = mel.iter().cloned().fold(f32::MIN, f32::max);
    for v in mel.iter_mut() {
        *v = (v.max(top - 8.0) + 4.0) / 4.0;
    }
    mel
}

// ---------- words from tokens ----------

/// Whisper's special tokens (multilingual models), read from
/// added_tokens.json when it's there.
#[derive(Clone, Debug)]
pub struct Specials {
    pub eot: i64,
    pub sot: i64,
    pub italian: i64,
    pub transcribe: i64,
    pub no_timestamps: i64,
    pub timestamp_begin: i64,
}

impl Default for Specials {
    fn default() -> Self {
        Specials { eot: 50257, sot: 50258, italian: 50274, transcribe: 50359, no_timestamps: 50363, timestamp_begin: 50364 }
    }
}

impl Specials {
    fn from_added(added: &HashMap<String, i64>) -> Self {
        let d = Specials::default();
        let get = |k: &str, or: i64| added.get(k).copied().unwrap_or(or);
        let no_ts = get("<|notimestamps|>", d.no_timestamps);
        Specials {
            eot: get("<|endoftext|>", d.eot),
            sot: get("<|startoftranscript|>", d.sot),
            italian: get("<|it|>", d.italian),
            transcribe: get("<|transcribe|>", d.transcribe),
            no_timestamps: no_ts,
            timestamp_begin: get("<|0.00|>", no_ts + 1),
        }
    }
}

/// GPT-2's byte ↔ character table, reversed: character → byte.
fn byte_decoder() -> HashMap<char, u8> {
    let mut bs: Vec<u32> = (b'!' as u32..=b'~' as u32).chain(0xA1..=0xAC).chain(0xAE..=0xFF).collect();
    let mut cs: Vec<u32> = bs.clone();
    let mut n = 0;
    for b in 0..256u32 {
        if !bs.contains(&b) {
            bs.push(b);
            cs.push(256 + n);
            n += 1;
        }
    }
    bs.iter().zip(&cs).filter_map(|(&b, &c)| char::from_u32(c).map(|ch| (ch, b as u8))).collect()
}

/// Turns token ids back into text.
pub struct Detokenizer {
    pieces: HashMap<i64, Vec<u8>>,
}

impl Detokenizer {
    pub fn new(vocab: &HashMap<String, i64>) -> Self {
        let bytes = byte_decoder();
        let pieces = vocab
            .iter()
            .map(|(piece, &id)| (id, piece.chars().filter_map(|c| bytes.get(&c).copied()).collect()))
            .collect();
        Detokenizer { pieces }
    }

    pub fn text(&self, ids: &[i64]) -> String {
        let bytes: Vec<u8> = ids.iter().filter_map(|id| self.pieces.get(id)).flatten().copied().collect();
        String::from_utf8_lossy(&bytes).trim().to_string()
    }
}

/// Whisper's timestamp rules on one step's scores: pairs of timestamps, never
/// going back in time, no other special tokens.
pub fn apply_rules(logits: &mut [f32], sampled: &[i64], sp: &Specials) {
    let ts = sp.timestamp_begin as usize;
    let len = logits.len();
    for v in logits.iter_mut().take(ts.min(len)).skip(sp.eot as usize + 1) {
        *v = f32::NEG_INFINITY;
    }
    if sampled.is_empty() {
        // the first token is a timestamp
        for v in logits.iter_mut().take(ts) {
            *v = f32::NEG_INFINITY;
        }
        return;
    }
    let last_ts = sampled.last().is_some_and(|&t| t >= sp.timestamp_begin);
    let before_ts = sampled.len() < 2 || sampled[sampled.len() - 2] >= sp.timestamp_begin;
    if last_ts {
        if before_ts {
            for v in logits.iter_mut().skip(ts) {
                *v = f32::NEG_INFINITY;
            }
        } else {
            for v in logits.iter_mut().take(sp.eot as usize) {
                *v = f32::NEG_INFINITY;
            }
        }
    }
    if let Some(&latest) = sampled.iter().rev().find(|&&t| t >= sp.timestamp_begin) {
        // time never goes backwards (an end may equal its start's next)
        let floor = if last_ts && !before_ts { latest } else { latest + 1 };
        for v in logits.iter_mut().take(floor.max(sp.timestamp_begin) as usize).skip(ts) {
            *v = f32::NEG_INFINITY;
        }
    }
}

/// Tokens of one 30 s window → lines with times (ms from the window's start).
pub fn segments(tokens: &[i64], sp: &Specials, words: &Detokenizer) -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    let mut start: Option<u32> = None;
    let mut text: Vec<i64> = Vec::new();
    for &t in tokens {
        if t >= sp.timestamp_begin {
            let ms = ((t - sp.timestamp_begin) * 20) as u32;
            match start {
                None => start = Some(ms),
                Some(s) => {
                    let line = words.text(&text);
                    if !line.is_empty() {
                        out.push((s, ms.max(s), line));
                    }
                    text.clear();
                    start = None;
                }
            }
        } else if t < sp.eot {
            text.push(t);
        }
    }
    // words after the last timestamp: up to the end of the window
    let line = words.text(&text);
    if !line.is_empty() {
        let s = start.unwrap_or(0);
        out.push((s, (WINDOW_SEC as u32 * 1000).max(s), line));
    }
    out
}

// ---------- the model ----------

/// A piece is written down only if Whisper thinks it's at least this likely
/// to be Italian (other languages are skipped).
const ITALIAN_AT_LEAST: f32 = 0.3;

/// How likely Italian is, from Whisper's scores for the languages
/// (`langs`), where Italian is at `italian`.
pub fn italian_share(langs: &[f32], italian: usize) -> f32 {
    if italian >= langs.len() {
        return 1.0; // can't tell: don't skip
    }
    let top = langs.iter().cloned().fold(f32::MIN, f32::max);
    let sum: f32 = langs.iter().map(|x| (x - top).exp()).sum();
    (langs[italian] - top).exp() / sum
}

fn read_json(path: &Path) -> Option<HashMap<String, i64>> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn session(path: &Path) -> Result<ort::session::Session, String> {
    fn build(path: &Path) -> ort::Result<ort::session::Session> {
        Ok(ort::session::Session::builder()?.with_intra_threads(2)?.commit_from_file(path)?)
    }
    build(path).map_err(|e| format!("couldn't load Whisper: {e}"))
}

const MAX_TOKENS: usize = 200;

/// Whisper loaded and ready: give it up to 30 seconds of 16 kHz sound at a
/// time. Used for whole files (below) and for Stream's live listening.
pub struct Listener {
    encoder: ort::session::Session,
    decoder: ort::session::Session,
    sp: Specials,
    words: Detokenizer,
}

impl Listener {
    pub fn open(model: &Path) -> Result<Self, String> {
        let vocab = read_json(&model.join("vocab.json")).ok_or("Whisper's word list is missing")?;
        let added = read_json(&model.join("added_tokens.json")).unwrap_or_default();
        Ok(Listener {
            sp: Specials::from_added(&added),
            words: Detokenizer::new(&vocab),
            encoder: session(&model.join("encoder.onnx"))?,
            decoder: session(&model.join("decoder.onnx"))?,
        })
    }

    /// The Italian lines in this piece of sound: (start ms, end ms, text),
    /// times from the piece's start. Near silence and Whisper's filler for
    /// music ("[Musica]", "Sottotitoli a cura di…") give nothing.
    pub fn hear(&mut self, window: &[f32]) -> Result<Vec<(u32, u32, String)>, String> {
        use ort::value::Tensor;

        let loud = (window.iter().map(|x| x * x).sum::<f32>() / window.len().max(1) as f32).sqrt();
        if loud < 0.003 {
            return Ok(Vec::new());
        }
        let sp = &self.sp;
        let mel = log_mel(window);
        let input = Tensor::from_array(([1usize, N_MELS, FRAMES], mel)).map_err(|e| e.to_string())?;
        let out = self.encoder.run(ort::inputs!["input_features" => input]).map_err(|e| format!("Whisper's encoder failed: {e}"))?;
        let (_, hidden) = out[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
        let hidden: Vec<f32> = hidden.to_vec();
        drop(out);
        let width = hidden.len() / 1500;

        // Which language is this piece? Whisper guesses from the first step.
        // Not Italian (a Japanese intro, an English ad…): skip it, rather
        // than have Whisper force it into made-up Italian.
        {
            let ids = Tensor::from_array(([1usize, 1usize], vec![sp.sot])).map_err(|e| e.to_string())?;
            let states = Tensor::from_array(([1usize, 1500, width], hidden.clone())).map_err(|e| e.to_string())?;
            let out = self
                .decoder
                .run(ort::inputs!["input_ids" => ids, "encoder_hidden_states" => states])
                .map_err(|e| format!("Whisper's decoder failed: {e}"))?;
            let (_, logits) = out[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
            let first = (sp.sot + 1) as usize;
            let last = (sp.transcribe - 2) as usize; // the language tokens (before <|translate|>)
            if last < logits.len() && first < last {
                let share = italian_share(&logits[first..=last], (sp.italian as usize).saturating_sub(first));
                if share < ITALIAN_AT_LEAST {
                    return Ok(Vec::new());
                }
            }
        }

        let mut tokens: Vec<i64> = vec![sp.sot, sp.italian, sp.transcribe];
        let prompt = tokens.len();
        for _ in 0..MAX_TOKENS {
            let n = tokens.len();
            let ids = Tensor::from_array(([1usize, n], tokens.clone())).map_err(|e| e.to_string())?;
            let states = Tensor::from_array(([1usize, 1500, width], hidden.clone())).map_err(|e| e.to_string())?;
            let out = self
                .decoder
                .run(ort::inputs!["input_ids" => ids, "encoder_hidden_states" => states])
                .map_err(|e| format!("Whisper's decoder failed: {e}"))?;
            let (_, logits) = out[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
            let vocab_size = logits.len() / n;
            let mut last = logits[(n - 1) * vocab_size..].to_vec();
            apply_rules(&mut last, &tokens[prompt..], sp);
            let next = last
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(i, _)| i as i64)
                .unwrap_or(sp.eot);
            if next == sp.eot {
                break;
            }
            tokens.push(next);
            // stuck repeating the same few tokens: stop this window
            if tokens.len() > prompt + 24 {
                let tail = &tokens[tokens.len() - 12..];
                if tail[..6] == tail[6..] {
                    break;
                }
            }
        }
        Ok(segments(&tokens[prompt..], sp, &self.words).into_iter().filter(|(_, _, text)| !is_filler(text)).collect())
    }
}

/// Whisper's filler for music or silence.
pub fn is_filler(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    lower.is_empty() || lower.starts_with('[') || lower.starts_with('(') || lower.contains("sottotitoli")
}

/// Listen to a whole file. `report(done_sec, total_sec)` as it goes.
pub fn transcribe_file(path: &Path, model: &Path, report: impl Fn(f64, f64)) -> Result<Vec<Cue>, String> {
    let mut listener = Listener::open(model)?;
    let mut cues: Vec<Cue> = Vec::new();
    let mut failure: Option<String> = None;
    read_windows(path, |window, start_sec, total_sec| {
        report(start_sec, total_sec);
        match listener.hear(window) {
            Ok(lines) => {
                let base = (start_sec * 1000.0) as u32;
                for (s, e, text) in lines {
                    cues.push(Cue { start_ms: base + s, end_ms: base + e, text });
                }
                true
            }
            Err(e) => {
                failure = Some(e);
                false
            }
        }
    })?;
    if let Some(e) = failure {
        return Err(e);
    }
    Ok(cues)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_languages_are_skipped() {
        // Italian clearly on top
        assert!(italian_share(&[0.0, 5.0, 1.0], 1) > 0.9);
        // Japanese on top, Italian far behind
        assert!(italian_share(&[8.0, 1.0, 0.0], 1) < ITALIAN_AT_LEAST);
        // out of range: don't skip
        assert_eq!(italian_share(&[1.0], 5), 1.0);
    }

    #[test]
    fn mel_scale_round_trips() {
        for hz in [0.0, 300.0, 1000.0, 4000.0, 8000.0] {
            assert!((mel_to_hz(hz_to_mel(hz)) - hz).abs() < 1e-6);
        }
        let f = mel_filters();
        assert_eq!(f.len(), N_MELS * BINS);
        assert!(f.iter().all(|w| *w >= 0.0));
    }

    #[test]
    fn spectrogram_has_whispers_shape() {
        let tone: Vec<f32> = (0..16_000).map(|i| (i as f32 * 440.0 * 2.0 * std::f32::consts::PI / 16_000.0).sin() * 0.5).collect();
        let mel = log_mel(&tone);
        assert_eq!(mel.len(), N_MELS * FRAMES);
        let top = mel.iter().cloned().fold(f32::MIN, f32::max);
        let low = mel.iter().cloned().fold(f32::MAX, f32::min);
        assert!(top <= 1.6 && low >= top - 2.01, "{low} {top}");
    }

    #[test]
    fn resampling_keeps_length_right() {
        assert_eq!(resample(&vec![0.0; 44_100], 44_100, 16_000).len(), 16_000);
        assert_eq!(resample(&[1.0, 3.0], 1, 2), vec![1.0, 2.0, 3.0, 3.0]);
    }

    #[test]
    fn tokens_become_timed_lines() {
        let sp = Specials::default();
        let bytes = byte_decoder();
        assert_eq!(bytes.get(&'Ġ'), Some(&b' '));
        let mut vocab = HashMap::new();
        vocab.insert("Ciao".to_string(), 1);
        vocab.insert("Ġa".to_string(), 2);
        vocab.insert("Ġtutti".to_string(), 3);
        vocab.insert("Ġperché".chars().map(|c| if c == 'é' { 'Ã' } else { c }).collect::<String>() + "©", 4);
        let words = Detokenizer::new(&vocab);
        let t = sp.timestamp_begin;
        let lines = segments(&[t, 1, 2, 3, t + 100, t + 100, 4, t + 150], &sp, &words);
        assert_eq!(lines, vec![(0, 2000, "Ciao a tutti".to_string()), (2000, 3000, "perché".to_string())]);
        assert!(to_srt(&[Cue { start_ms: 61_500, end_ms: 63_000, text: "Ciao".into() }]).contains("00:01:01,500 --> 00:01:03,000"));
    }

    #[test]
    fn timestamp_rules() {
        let sp = Specials::default();
        let size = sp.timestamp_begin as usize + 1501;
        let mut first = vec![0f32; size];
        apply_rules(&mut first, &[], &sp);
        assert!(first[100].is_infinite() && first[sp.timestamp_begin as usize].is_finite());
        // after an opening timestamp: text or a closing timestamp later in time
        let mut after_open = vec![0f32; size];
        apply_rules(&mut after_open, &[sp.timestamp_begin + 10, 5], &sp);
        assert!(after_open[5].is_finite());
        assert!(after_open[(sp.timestamp_begin + 5) as usize].is_infinite());
        assert!(after_open[(sp.timestamp_begin + 11) as usize].is_finite());
        // a pair just closed: text next
        let mut closed = vec![0f32; size];
        apply_rules(&mut closed, &[sp.timestamp_begin, 5, sp.timestamp_begin + 50, sp.timestamp_begin + 50], &sp);
        assert!(closed[(sp.timestamp_begin + 60) as usize].is_infinite());
        assert!(closed[5].is_finite());
        // special tokens never
        assert!(closed[sp.transcribe as usize].is_infinite());
    }
}