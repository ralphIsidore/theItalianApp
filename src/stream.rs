//! Stream: watch on the web inside the app, and listen along.
//!
//! The browser itself is Kotlin (ItalianBrowser in android/MainActivity.kt):
//! Android's own WebView over the top part of the screen, with a tap on the
//! sound of the video playing in it. This file is the Rust half:
//!
//! * reading the browser's events (page, title, video time, playing or not);
//! * cutting the sound into 20-second pieces and handing them to Whisper on
//!   its own thread (`Worker`), so the screen never waits;
//! * each page with a video is an episode: a 'link' row in `videos`, so it
//!   appears in your Library with its words, scores and watch time like any
//!   other video;
//! * the first time you watch, the words are only written down, quietly, in
//!   the background (Whisper is 20-30 seconds behind, and words that late
//!   would only get in the way). They're saved as the episode's subtitles,
//!   by where they are in the video;
//! * when you watch it again, those subtitles show in step with the video,
//!   like your own files, and parts already written aren't listened to again
//!   (less battery). Hearing them counts again each time.
//!
//! Nothing from the site is downloaded or kept: only the words.
//! Asterisk: legal and store check before selling (REVISIT.md).

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use rusqlite::{params, OptionalExtension};

use crate::library;
use crate::store;
use crate::transcribe::{self, Listener, SAMPLE_RATE};
use crate::videos::{self, Cue};

/// Sound handed to Whisper at a time.
pub const WINDOW_SEC: usize = 20;
pub const WINDOW_SAMPLES: usize = SAMPLE_RATE as usize * WINDOW_SEC;
/// A shorter piece is still worth sending when the video pauses or jumps.
pub const MIN_SAMPLES: usize = SAMPLE_RATE as usize * 4;
/// How much of the screen the browser takes (its ⤢ button makes it the whole screen).
pub const BROWSER_PERCENT: i32 = 70;
/// Where a new Stream starts.
pub const HOME: &str = "https://www.raiplay.it";

pub const PAUSE_JS: &str = "document.querySelectorAll('video, audio').forEach(function (m) { m.pause(); });";
pub const PLAY_JS: &str = "var m = document.querySelector('video'); if (m) m.play();";

// ---------- what the browser says ----------

#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    Url(String),
    Title(String),
    /// listening, playing, paused, silent, blocked, novideo, failed
    Status(String),
    /// seconds, length in seconds (None: unknown or live), playing
    Time { at: f64, length: Option<f64>, playing: bool },
    /// the browser now takes this % of the screen
    Size(i32),
    /// the video plays inside another site's player frame, at this address
    Frame(String),
    Close,
}

pub fn parse_event(raw: &str) -> Option<Event> {
    let (kind, rest) = raw.split_once(':').unwrap_or((raw, ""));
    Some(match kind {
        "url" => Event::Url(rest.to_string()),
        "title" => Event::Title(rest.trim().to_string()),
        "status" => Event::Status(rest.to_string()),
        "close" => Event::Close,
        "frame" if rest.starts_with("http") => Event::Frame(rest.to_string()),
        "size" => Event::Size(rest.trim().parse::<i32>().ok()?.clamp(20, 100)),
        "time" => {
            let mut parts = rest.split(',');
            let at: f64 = parts.next()?.trim().parse().ok()?;
            let length: f64 = parts.next()?.trim().parse().ok()?;
            let playing = parts.next()?.trim() == "1";
            Event::Time {
                at: if at.is_finite() { at.max(0.0) } else { 0.0 },
                length: (length.is_finite() && length > 0.0).then_some(length),
                playing,
            }
        }
        _ => return None,
    })
}

/// Which episode a web address is: YouTube by its video, anything else by
/// the address without its #part.
pub fn episode_key(url: &str) -> String {
    if let Some(yt) = library::youtube_id(url) {
        return format!("yt:{yt}");
    }
    url.split('#').next().unwrap_or(url).trim_end_matches('/').to_string()
}

/// The episode for this page: found again if you've watched it before,
/// otherwise added to your videos as a link.
pub fn episode_for(url: &str, title: &str) -> Option<String> {
    let url = url.split('#').next().unwrap_or(url).to_string();
    let title = clean_title(title);
    store::write(|tx| {
        if library::youtube_id(&url).is_none() {
            let found: Option<String> =
                tx.query_row("SELECT id FROM videos WHERE origin = 'link' AND location = ?1", params![url], |r| r.get(0)).optional()?;
            if let Some(id) = found {
                library::touch_video(tx, &id)?;
                return Ok(Some(id));
            }
        }
        let id = library::add_video_link(tx, &url, (!title.is_empty()).then_some(title.as_str()))?;
        if let Some(id) = &id {
            library::touch_video(tx, id)?;
        }
        Ok(id)
    })
    .flatten()
}

/// Give the episode the page's title, unless you renamed it yourself.
pub fn name_episode(id: &str, title: &str) {
    let title = clean_title(title);
    if title.is_empty() {
        return;
    }
    store::write(|tx| {
        tx.execute(
            "UPDATE videos SET title = ?1 WHERE id = ?2 AND (title = COALESCE(site, '') OR title = '' OR title = location)",
            params![title, id],
        )
    });
}

/// A page title without the site's name tacked on, at most 120 characters.
pub fn clean_title(title: &str) -> String {
    let mut t = title.trim();
    for tail in [" - YouTube", " | RaiPlay", " - RaiPlay", " | Mediaset Infinity"] {
        if let Some(cut) = t.strip_suffix(tail) {
            t = cut.trim();
        }
    }
    if t.starts_with("http") || t == "about:blank" {
        return String::new();
    }
    t.chars().take(120).collect()
}

// ---------- the episode's subtitles ----------

/// Put Whisper's lines (times from `base_ms`, where the piece starts in the
/// video) into the episode's subtitles, leaving out parts already written.
/// Returns the lines added.
pub fn merge_lines(cues: &mut Vec<Cue>, base_ms: u32, lines: &[(u32, u32, String)]) -> Vec<Cue> {
    let mut added = Vec::new();
    for (s, e, text) in lines {
        let start = base_ms + s;
        let end = (base_ms + e).max(start + 500);
        let written = cues.iter().any(|c| {
            let c_end = c.end_ms.max(c.start_ms + 500);
            start + 1000 >= c.start_ms && start < c_end
        });
        if written {
            continue;
        }
        let cue = Cue { start_ms: start, end_ms: end, text: text.clone() };
        cues.push(cue.clone());
        added.push(cue);
    }
    cues.sort_by_key(|c| c.start_ms);
    added
}

/// Whisper heard `lines` in the episode: save the new ones as subtitles
/// (which links its words) and count all of them as heard. Returns the new
/// subtitle lines.
pub fn save_heard(id: &str, base_ms: u32, lines: &[(u32, u32, String)]) -> Vec<Cue> {
    if lines.is_empty() {
        return Vec::new();
    }
    let mut cues: Vec<Cue> = videos::load_cues(id).into_iter().filter(|c| c.end_ms > 0).collect();
    let added = merge_lines(&mut cues, base_ms, lines);
    if !added.is_empty() {
        let _ = videos::save_pasted(id, &transcribe::to_srt(&cues));
    }
    let heard: Vec<&str> = lines.iter().map(|(_, _, t)| t.as_str()).collect();
    videos::record_heard(id, &heard.join("\n"));
    added
}

/// The episode's subtitles with times (what was written on earlier watches).
pub fn timed_cues(id: &str) -> Vec<Cue> {
    videos::load_cues(id).into_iter().filter(|c| c.end_ms > 0).collect()
}

/// Is the stretch `from_ms`..`to_ms` already written? (Most of it inside
/// subtitle lines, allowing the short pauses between them.)
pub fn covered(cues: &[Cue], from_ms: u32, to_ms: u32) -> bool {
    if to_ms <= from_ms || cues.is_empty() {
        return false;
    }
    // the lines, each stretched by 3 s of pause after it, clipped to the stretch
    let mut spans: Vec<(u32, u32)> = cues
        .iter()
        .map(|c| (c.start_ms.max(from_ms), (c.end_ms + 3000).min(to_ms)))
        .filter(|(s, e)| e > s)
        .collect();
    spans.sort();
    let (mut inside, mut reached) = (0u32, from_ms);
    for (s, e) in spans {
        let s = s.max(reached);
        if e > s {
            inside += e - s;
            reached = e;
        }
    }
    inside * 10 >= (to_ms - from_ms) * 8
}

/// Subtitle lines counted as heard this watch, by their start time (so new
/// lines slotting in between don't mix things up).
#[derive(Default, Clone, PartialEq)]
pub struct HeardTimes(pub std::collections::BTreeSet<u32>);

impl HeardTimes {
    /// Lines that ended before `ms` (in the last minute) and weren't counted yet: their text.
    pub fn take_new(&mut self, cues: &[Cue], ms: u32) -> String {
        let mut text = Vec::new();
        for c in cues {
            if c.end_ms > 0 && c.end_ms <= ms && c.end_ms + 60_000 > ms && self.0.insert(c.start_ms) {
                text.push(c.text.as_str());
            }
        }
        text.join("\n")
    }
}

// ---------- Whisper on its own thread ----------

pub struct Job {
    pub episode: String,
    pub base_ms: u32,
    pub samples: Vec<f32>,
}

pub struct Heard {
    pub episode: String,
    pub base_ms: u32,
    pub lines: Result<Vec<(u32, u32, String)>, String>,
}

/// Whisper, listening on its own thread. Stops when dropped.
pub struct Worker {
    jobs: Sender<Job>,
    heard: Receiver<Heard>,
    busy: Arc<AtomicUsize>,
}

impl Worker {
    pub fn start(model: PathBuf) -> Self {
        let (jobs, inbox) = channel::<Job>();
        let (outbox, heard) = channel::<Heard>();
        let busy = Arc::new(AtomicUsize::new(0));
        let counter = busy.clone();
        std::thread::spawn(move || {
            let mut listener: Option<Listener> = None;
            for job in inbox {
                let lines = match &mut listener {
                    Some(l) => l.hear(&job.samples),
                    None => match Listener::open(&model) {
                        Ok(mut l) => {
                            let r = l.hear(&job.samples);
                            listener = Some(l);
                            r
                        }
                        Err(e) => Err(e),
                    },
                };
                counter.fetch_sub(1, Ordering::SeqCst);
                if outbox.send(Heard { episode: job.episode, base_ms: job.base_ms, lines }).is_err() {
                    break;
                }
            }
        });
        Worker { jobs, heard, busy }
    }

    /// Hand over a piece. False if Whisper is still two pieces behind (the
    /// piece is then skipped, so the words stay close to the video).
    pub fn send(&self, job: Job) -> bool {
        if self.busy.load(Ordering::SeqCst) >= 2 {
            return false;
        }
        self.busy.fetch_add(1, Ordering::SeqCst);
        if self.jobs.send(job).is_err() {
            self.busy.fetch_sub(1, Ordering::SeqCst);
            return false;
        }
        true
    }

    pub fn take(&self) -> Option<Heard> {
        self.heard.try_recv().ok()
    }

    pub fn working(&self) -> bool {
        self.busy.load(Ordering::SeqCst) > 0
    }
}

// ---------- gathering the sound ----------

/// The sound gathered for the next piece, and where it starts in the video.
#[derive(Default)]
pub struct Gather {
    pub samples: Vec<f32>,
    pub base_ms: u32,
    /// ticks since sound last came in
    pub quiet_ticks: u32,
}

impl Gather {
    /// Add sound heard at video time `at_ms`. Returns a piece to send if one
    /// is ready: 20 seconds, or what there was before the video jumped.
    pub fn add(&mut self, pcm: &[i16], at_ms: u32) -> Option<(u32, Vec<f32>)> {
        let mut out = None;
        if !self.samples.is_empty() {
            // the video jumped (seek): don't glue two parts together
            let expected = self.base_ms + (self.samples.len() as u64 * 1000 / SAMPLE_RATE as u64) as u32;
            if at_ms.abs_diff(expected) > 4000 {
                out = self.cut(MIN_SAMPLES);
            }
        }
        if self.samples.is_empty() {
            self.base_ms = at_ms;
        }
        self.samples.extend(pcm.iter().map(|s| *s as f32 / 32768.0));
        self.quiet_ticks = 0;
        if out.is_none() && self.samples.len() >= WINDOW_SAMPLES {
            out = self.cut(0);
        }
        out
    }

    /// No sound this tick: after two seconds of nothing (paused), send what
    /// there is if it's long enough.
    pub fn idle(&mut self) -> Option<(u32, Vec<f32>)> {
        self.quiet_ticks += 1;
        if self.quiet_ticks == 8 {
            return self.cut(MIN_SAMPLES);
        }
        None
    }

    /// Take the gathered sound if it's at least `min` samples; either way start over.
    pub fn cut(&mut self, min: usize) -> Option<(u32, Vec<f32>)> {
        let samples = std::mem::take(&mut self.samples);
        let base = self.base_ms;
        (samples.len() >= min.max(1)).then_some((base, samples))
    }
}

// ---------- watch time ----------

/// Minutes for watch time: the video's length, or, for live and unknown
/// lengths, ten minutes past where you are.
pub fn total_minutes(at_sec: f64, length: Option<f64>) -> u32 {
    match length {
        Some(l) => (l / 60.0).ceil() as u32,
        None => (at_sec / 60.0) as u32 + 10,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_browser_events() {
        assert_eq!(parse_event("url:https://x.it/a"), Some(Event::Url("https://x.it/a".into())));
        assert_eq!(parse_event("close"), Some(Event::Close));
        assert_eq!(parse_event("size:100"), Some(Event::Size(100)));
        assert_eq!(parse_event("frame:https://player.example/e/1"), Some(Event::Frame("https://player.example/e/1".into())));
        assert_eq!(parse_event("frame:javascript:x"), None);
        assert_eq!(parse_event("time:12.5,600.0,1"), Some(Event::Time { at: 12.5, length: Some(600.0), playing: true }));
        assert_eq!(parse_event("time:3.0,-1.0,0"), Some(Event::Time { at: 3.0, length: None, playing: false }));
        assert_eq!(parse_event("time:3.0,Infinity,1"), Some(Event::Time { at: 3.0, length: None, playing: true }));
        assert_eq!(parse_event("time:NaN,NaN,1"), Some(Event::Time { at: 0.0, length: None, playing: true }));
        assert_eq!(parse_event("nonsense:1"), None);
    }

    #[test]
    fn episodes_by_address() {
        assert_eq!(episode_key("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=30"), "yt:dQw4w9WgXcQ");
        assert_eq!(episode_key("https://www.raiplay.it/video/a.html#x"), "https://www.raiplay.it/video/a.html");
        assert_eq!(clean_title("Il commissario - YouTube"), "Il commissario");
        assert_eq!(clean_title("https://www.raiplay.it/"), "");
    }

    #[test]
    fn parts_already_written_are_skipped() {
        let mut cues = Vec::new();
        let first = merge_lines(&mut cues, 10_000, &[(0, 2000, "ciao".into()), (2500, 4000, "come stai".into())]);
        assert_eq!(first.len(), 2);
        assert!(covered(&cues, 10_000, 14_000));
        assert!(!covered(&cues, 10_000, 30_000));
        assert_eq!(cues[0].start_ms, 10_000);
        // watching the same part again
        let again = merge_lines(&mut cues, 10_300, &[(0, 1800, "ciao!".into()), (2400, 4000, "come stai".into())]);
        assert!(again.is_empty());
        // a later part
        let later = merge_lines(&mut cues, 30_000, &[(0, 1000, "dopo".into())]);
        assert_eq!(later.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), vec!["dopo"]);
        assert_eq!(cues.len(), 3);
        // each line counts once a watch, by its start time
        let mut heard = HeardTimes::default();
        assert_eq!(heard.take_new(&cues, 15_000), "ciao\ncome stai");
        assert_eq!(heard.take_new(&cues, 16_000), "");
        heard.0.insert(30_000);
        assert_eq!(heard.take_new(&cues, 32_000), "");
    }

    #[test]
    fn sound_is_cut_into_pieces() {
        let mut g = Gather::default();
        let second = vec![1000i16; SAMPLE_RATE as usize];
        for i in 0..19 {
            assert!(g.add(&second, 5000 + i * 1000).is_none());
        }
        let (base, piece) = g.add(&second, 24_000).expect("20 seconds make a piece");
        assert_eq!(base, 5000);
        assert_eq!(piece.len(), WINDOW_SAMPLES);
        // a jump sends what there was (if long enough) and starts again
        for i in 0..5 {
            g.add(&second, 25_000 + i * 1000);
        }
        let (base, piece) = g.add(&second, 300_000).expect("a jump cuts");
        assert_eq!((base, piece.len()), (25_000, 5 * SAMPLE_RATE as usize));
        assert_eq!(g.base_ms, 300_000);
        // pausing: after eight quiet ticks
        for _ in 0..7 {
            assert!(g.idle().is_none());
        }
        assert!(g.idle().is_none(), "one second isn't worth sending");
        assert_eq!(total_minutes(30.0, Some(601.0)), 11);
        assert_eq!(total_minutes(125.0, None), 12);
    }
}
