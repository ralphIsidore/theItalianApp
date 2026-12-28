//! Natural narrator voices: Sara and Nicola, two small (about 9 MB each)
//! Italian voices distilled from Kokoro-82M ("Teacher in the Loop", Fabio
//! Angela, 2026). Each is unlocked in the Market; the first time it's used,
//! its file downloads in the background, and the phone's voice speaks until
//! it arrives.
//!
//! * LICENCE NOT CONFIRMED FOR RELEASE: the Space's README says the weights
//!   are Apache-2.0, but there is no separate model repo or licence file yet.
//!   See REVISIT.md. Do not ship until it's confirmed; otherwise remove this.
//!
//! The model reads Kokoro's phoneme alphabet, not spelling. eSpeak NG (what
//! the original uses) is GPL, so instead `phonemes()` converts Italian
//! spelling with its own rules, stress included (last-but-one syllable
//! unless an accent says otherwise; little words unstressed).
//!
//! Inputs: `input_ids` (int64 [1, n], 0 at both ends) and `speed` (f32 [1]).
//! Output: the waveform, 24 kHz mono.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The natural voices: (Market key, file name).
pub const VOICES: [(&str, &str); 2] = [("voice-sara", "if_sara.onnx"), ("voice-nicola", "im_nicola.onnx")];
const BASE_URL: &str = "https://huggingface.co/spaces/MithrilMan/teacher-in-the-loop/resolve/main/models/";
const SAMPLE_RATE: u32 = 24_000;
/// The model's longest input, in phonemes.
const MAX_PHONEMES: usize = 500;

/// Is this Market voice one of the natural ones?
pub fn is_natural(key: &str) -> bool {
    VOICES.iter().any(|(k, _)| *k == key)
}

fn file_name(key: &str) -> Option<&'static str> {
    VOICES.iter().find(|(k, _)| *k == key).map(|(_, f)| *f)
}

fn dir() -> Option<PathBuf> {
    crate::state::app_data_dir().map(|d| d.join("models").join("narrator"))
}

/// Is this voice's file on the phone?
pub fn is_ready(key: &str) -> bool {
    match (dir(), file_name(key)) {
        (Some(d), Some(f)) => d.join(f).is_file(),
        _ => false,
    }
}

// ---------- download ----------

static DOWNLOADING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Fetch this voice's file in the background, if it isn't here or on its way.
pub fn prepare(key: &str) {
    let (Some(dir), Some(name)) = (dir(), file_name(key)) else { return };
    if dir.join(name).is_file() {
        return;
    }
    {
        let Ok(mut busy) = DOWNLOADING.lock() else { return };
        if busy.iter().any(|k| k == key) {
            return;
        }
        busy.push(key.to_string());
    }
    let key = key.to_string();
    std::thread::Builder::new()
        .name("narrator-download".into())
        .spawn(move || {
            if let Err(e) = fetch(&format!("{BASE_URL}{name}"), &dir, name) {
                eprintln!("narrator: {e}");
            }
            if let Ok(mut busy) = DOWNLOADING.lock() {
                busy.retain(|k| *k != key);
            }
        })
        .ok();
}

fn fetch(url: &str, dir: &std::path::Path, name: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let part = dir.join(format!("{name}.part"));
    let response = ureq::get(url).call().map_err(|e| format!("download failed: {e}"))?;
    let mut reader = response.into_reader();
    let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    std::io::copy(&mut reader, &mut out).map_err(|e| e.to_string())?;
    std::fs::rename(&part, dir.join(name)).map_err(|e| e.to_string())
}

// ---------- Italian spelling → Kokoro phonemes ----------

/// Little words that carry no stress of their own.
const UNSTRESSED: [&str; 40] = [
    "il", "lo", "la", "i", "gli", "le", "l", "un", "uno", "una", "di", "a", "da", "in", "con", "su", "per", "tra", "fra",
    "e", "o", "ma", "se", "che", "non", "mi", "ti", "si", "ci", "vi", "ne", "del", "della", "al", "alla", "nel",
    "nella", "dal", "sul", "come",
];

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u')
}

fn plain(c: char) -> (char, bool) {
    match c {
        'à' | 'á' => ('a', true),
        'è' | 'é' => ('e', true),
        'ì' | 'í' => ('i', true),
        'ò' | 'ó' => ('o', true),
        'ù' | 'ú' => ('u', true),
        _ => (c, false),
    }
}

/// One Italian word as phonemes, stress mark (ˈ) before the stressed vowel.
pub fn word_phonemes(word: &str) -> String {
    let lower = word.to_lowercase();
    let mut letters: Vec<char> = Vec::new();
    let mut accent_at: Option<usize> = None;
    for c in lower.chars().filter(|c| c.is_alphabetic()) {
        let (p, accented) = plain(c);
        if accented {
            accent_at = Some(letters.len());
        }
        letters.push(p);
    }
    let at = |i: usize| letters.get(i).copied().unwrap_or(' ');

    // sounds, with which ones are vowel nuclei (where stress can go)
    let mut sounds: Vec<(String, bool, Option<usize>)> = Vec::new(); // (sound, nucleus, letter index)
    let mut i = 0;
    while i < letters.len() {
        let c = letters[i];
        let next = at(i + 1);
        let after = at(i + 2);
        let soft = matches!(next, 'e' | 'i');
        let prev_vowel = i > 0 && is_vowel(letters[i - 1]);
        let (sound, step): (&str, usize) = match c {
            's' if next == 'c' && after == 'i' && is_vowel(at(i + 3)) => ("ʃ", 3),
            's' if next == 'c' && matches!(after, 'e' | 'i') => ("ʃ", 2),
            's' if prev_vowel && is_vowel(next) => ("z", 1),
            's' if matches!(next, 'b' | 'd' | 'g' | 'l' | 'm' | 'n' | 'r' | 'v') => ("z", 1),
            'c' if next == 'c' && matches!(after, 'e' | 'i') => ("t", 1),
            'g' if next == 'g' && matches!(after, 'e' | 'i') => ("d", 1),
            'c' if next == 'h' => ("k", 2),
            'g' if next == 'h' => ("ɡ", 2),
            'c' if next == 'i' && is_vowel(after) && accent_at != Some(i + 1) => ("ʧ", 2),
            'g' if next == 'i' && is_vowel(after) && accent_at != Some(i + 1) => ("ʤ", 2),
            'c' if soft => ("ʧ", 1),
            'g' if next == 'n' => ("ɲ", 2),
            'g' if next == 'l' && after == 'i' && is_vowel(at(i + 3)) => ("ʎ", 3),
            'g' if next == 'l' && after == 'i' => ("ʎi", 3),
            'g' if soft => ("ʤ", 1),
            'g' => ("ɡ", 1),
            'q' if next == 'u' => ("kw", 2),
            'c' | 'k' | 'q' => ("k", 1),
            'h' => ("", 1),
            'z' if next == 'z' => ("t", 1),
            'z' => ("ʦ", 1),
            // n before a hard c or g: ŋ (banca, lungo), not before soft ones (buongiorno)
            'n' if matches!(next, 'q' | 'k') || (matches!(next, 'c' | 'g') && !matches!(after, 'e' | 'i' | 'n')) => ("ŋ", 1),
            'r' => ("r", 1),
            'j' | 'y' => ("j", 1),
            'w' => ("w", 1),
            'x' => ("ks", 1),
            // i or u next to another vowel and unstressed: a glide (piede, uomo)
            'i' if is_vowel(next) && accent_at != Some(i) && i > 0 => ("j", 1),
            'u' if is_vowel(next) && accent_at != Some(i) && i > 0 && !matches!(letters[i - 1], 'q' | 'g') => ("w", 1),
            v if is_vowel(v) => {
                sounds.push((v.to_string(), true, Some(i)));
                i += 1;
                continue;
            }
            other => {
                sounds.push((other.to_string(), false, None));
                i += 1;
                continue;
            }
        };
        if !sound.is_empty() {
            sounds.push((sound.to_string(), false, None));
        }
        i += step;
    }

    // stress: the accented vowel, else the last-but-one nucleus (or the only one)
    let nuclei: Vec<usize> = sounds.iter().enumerate().filter(|(_, s)| s.1).map(|(k, _)| k).collect();
    let stressed = match accent_at {
        Some(a) => sounds.iter().position(|s| s.2 == Some(a)),
        None if UNSTRESSED.contains(&lower.as_str()) => None,
        None if nuclei.len() >= 2 => Some(nuclei[nuclei.len() - 2]),
        None => nuclei.first().copied(),
    };
    let mut out = String::new();
    for (k, (s, _, _)) in sounds.iter().enumerate() {
        if Some(k) == stressed {
            out.push('ˈ');
        }
        out.push_str(s);
    }
    out
}

/// A sentence as phonemes: words in order, punctuation kept.
pub fn phonemes(text: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            out.push_str(&word_phonemes(word));
            word.clear();
        }
    };
    for c in text.chars() {
        if c.is_alphabetic() {
            word.push(c);
        } else if c == '\'' || c == '’' {
            // l'acqua: the article joins the next word
            word.push('\'');
            let joined = std::mem::take(&mut word);
            let head = joined.trim_end_matches('\'');
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            out.push_str(&word_phonemes(head));
        } else {
            flush(&mut word, &mut out);
            if matches!(c, ',' | '.' | '!' | '?' | ';' | ':' | '…') {
                out.push(c);
            }
        }
    }
    flush(&mut word, &mut out);
    out
}

/// Kokoro's phoneme ids (its vocab), 0 at both ends; unknown symbols dropped.
pub fn token_ids(phonemes: &str) -> Vec<i64> {
    let mut ids = vec![0i64];
    for c in phonemes.chars().take(MAX_PHONEMES) {
        let id = match c {
            ';' => 1, ':' => 2, ',' => 3, '.' => 4, '!' => 5, '?' => 6, '…' => 10, ' ' => 16,
            'ʣ' => 18, 'ʦ' => 20, 'a' => 43, 'b' => 44, 'd' => 46, 'e' => 47, 'f' => 48, 'h' => 50,
            'i' => 51, 'j' => 52, 'k' => 53, 'l' => 54, 'm' => 55, 'n' => 56, 'o' => 57, 'p' => 58,
            'r' => 60, 's' => 61, 't' => 62, 'u' => 63, 'v' => 64, 'w' => 65, 'z' => 68, 'ɔ' => 76,
            'ʤ' => 82, 'ɛ' => 86, 'ɡ' => 92, 'ŋ' => 112, 'ɲ' => 114, 'ʃ' => 131, 'ʧ' => 133, 'ʎ' => 143,
            'ʒ' => 147, 'ˈ' => 156, 'ˌ' => 157, 'ː' => 158,
            _ => continue,
        };
        ids.push(id);
    }
    ids.push(0);
    ids
}

// ---------- speaking ----------

/// The loaded voice: (key, session).
static SESSION: Mutex<Option<(String, ort::session::Session)>> = Mutex::new(None);
/// Bumped by `stop()` and by each new `say()`, so older speech stops.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Load a voice file (one thread: it's small and fast). Written like
/// models.rs's `build_session`, so `?` converts ort's error types.
fn build_session(path: &std::path::Path) -> ort::Result<ort::session::Session> {
    Ok(ort::session::Session::builder()?.with_intra_threads(1)?.commit_from_file(path)?)
}

fn synthesize(key: &str, text: &str, speed: f32) -> Result<Vec<f32>, String> {
    use ort::value::Tensor;
    let ids = token_ids(&phonemes(text));
    if ids.len() <= 2 {
        return Ok(Vec::new());
    }
    let mut guard = SESSION.lock().map_err(|_| "voice is busy".to_string())?;
    if guard.as_ref().map(|(k, _)| k.as_str()) != Some(key) {
        let path = dir().zip(file_name(key)).map(|(d, f)| d.join(f)).ok_or("no voice file")?;
        let session = build_session(&path).map_err(|e| format!("couldn't load the voice: {e}"))?;
        *guard = Some((key.to_string(), session));
    }
    let (_, session) = guard.as_mut().ok_or("voice not loaded")?;
    let n = ids.len();
    let input = Tensor::from_array(([1usize, n], ids)).map_err(|e| e.to_string())?;
    let speed = Tensor::from_array(([1usize], vec![speed])).map_err(|e| e.to_string())?;
    let outputs = session
        .run(ort::inputs!["input_ids" => input, "speed" => speed])
        .map_err(|e| format!("voice failed: {e}"))?;
    let (_, wave) = outputs[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
    Ok(wave.to_vec())
}

/// Speak `text` with a natural voice, sentence by sentence (blocking: call it
/// from a thread). A newer `say` or `stop` cuts it off.
pub fn say(key: &str, text: &str, speed: f32) -> Result<(), String> {
    let mine = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    for sentence in text.split_inclusive(['.', '!', '?', '\n']) {
        if GENERATION.load(Ordering::SeqCst) != mine {
            return Ok(());
        }
        let audio = synthesize(key, sentence.trim(), speed)?;
        if !audio.is_empty() {
            play(&audio, mine)?;
        }
    }
    Ok(())
}

/// Stop speaking now.
pub fn stop() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// Play 24 kHz mono audio on the speaker; returns when it ends or is stopped.
fn play(audio: &[f32], mine: u64) -> Result<(), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let device = cpal::default_host().default_output_device().ok_or("no speaker found")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();

    // to the speaker's rate (linear)
    let ratio = rate as f64 / SAMPLE_RATE as f64;
    let len = (audio.len() as f64 * ratio) as usize;
    let samples: Arc<Vec<f32>> = Arc::new(
        (0..len)
            .map(|i| {
                let x = i as f64 / ratio;
                let a = x.floor() as usize;
                let t = (x - a as f64) as f32;
                let s0 = audio.get(a).copied().unwrap_or(0.0);
                let s1 = audio.get(a + 1).copied().unwrap_or(s0);
                s0 + (s1 - s0) * t
            })
            .collect(),
    );
    let pos = Arc::new(Mutex::new(0usize));
    let done = Arc::new(AtomicBool::new(false));

    macro_rules! stream_for {
        ($t:ty, $conv:expr) => {{
            let (samples, pos, done) = (samples.clone(), pos.clone(), done.clone());
            device.build_output_stream(
                &config,
                move |data: &mut [$t], _: &cpal::OutputCallbackInfo| {
                    let mut p = pos.lock().unwrap();
                    for frame in data.chunks_mut(channels) {
                        let s = samples.get(*p).copied().unwrap_or(0.0);
                        for out in frame.iter_mut() {
                            *out = $conv(s);
                        }
                        *p += 1;
                    }
                    if *p >= samples.len() {
                        done.store(true, Ordering::SeqCst);
                    }
                },
                |e| eprintln!("narrator: {e}"),
                None,
            )
        }};
    }
    let stream = match format {
        cpal::SampleFormat::F32 => stream_for!(f32, |s: f32| s),
        cpal::SampleFormat::I16 => stream_for!(i16, |s: f32| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16),
        other => return Err(format!("unsupported speaker format: {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    while !done.load(Ordering::SeqCst) && GENERATION.load(Ordering::SeqCst) == mine {
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn italian_words_get_their_sounds_and_stress() {
        assert_eq!(word_phonemes("casa"), "kˈaza");
        assert_eq!(word_phonemes("ciao"), "ʧˈao");
        assert_eq!(word_phonemes("gnocchi"), "ɲˈokki");
        assert_eq!(word_phonemes("figlio"), "fˈiʎo");
        assert_eq!(word_phonemes("pizza"), "pˈitʦa");
        assert_eq!(word_phonemes("perché"), "perkˈe");
        assert_eq!(word_phonemes("città"), "ʧittˈa");
        assert_eq!(word_phonemes("buongiorno"), "bwonʤˈorno");
        assert_eq!(word_phonemes("il"), "il");
    }

    #[test]
    fn sentences_become_kokoro_ids() {
        let p = phonemes("Il gatto dorme.");
        assert_eq!(p, "il ɡˈatto dˈorme.");
        let ids = token_ids(&p);
        assert_eq!(ids.first(), Some(&0));
        assert_eq!(ids.last(), Some(&0));
        assert!(ids.contains(&156)); // the stress mark
        assert!(ids.contains(&4)); // the full stop
    }
}