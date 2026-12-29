//! Your own videos (episodes, films, clips), and how well you follow each one.
//!
//! * Library: add whole folders from the phone (Movies, Download, DCIM…).
//!   Files stay where they are.
//! * Subtitles: an .srt or .vtt file next to the video with the same name
//!   ("Episodio 3.mp4" + "Episodio 3.srt", or "Episodio 3.it.srt") is read
//!   for its words. Or paste the subtitles / a transcript in the player
//!   (works for YouTube links too).
//! * Listening along: while a video plays, the subtitle lines that go by are
//!   the words you heard. They're saved as exposure (never as practice hits).
//! * Episode words: each video's words against your Vault: how much you
//!   understood (by how often each word is said), the new words to add, and
//!   how that has changed since you first watched it.
//!
//! Only words that are in the app's Italian list count, and an episode whose
//! subtitles aren't Italian adds nothing (songs::looks_italian).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension, Result, Transaction};

use crate::songs::FoundFolder;
use crate::state::app_data_dir;
use crate::store;

/// Video types the phone's player usually plays.
pub const VIDEO_EXTS: [&str; 6] = ["mp4", "m4v", "webm", "mkv", "mov", "3gp"];

pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

// ---------- finding videos ----------

/// Where videos usually live.
pub fn video_roots() -> Vec<PathBuf> {
    #[cfg(target_os = "android")]
    let base = vec![PathBuf::from("/storage/emulated/0")];
    #[cfg(not(target_os = "android"))]
    let base: Vec<PathBuf> = std::env::var_os("HOME").map(PathBuf::from).into_iter().collect();
    let mut out = Vec::new();
    for b in base {
        for name in ["Movies", "Download", "Downloads", "DCIM", "Videos", "Pictures"] {
            let p = b.join(name);
            if p.is_dir() {
                out.push(p);
            }
        }
    }
    out
}

fn walk(dir: &Path, depth: u32, found: &mut BTreeMap<PathBuf, Vec<PathBuf>>) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let hidden = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
        if hidden {
            continue;
        }
        if path.is_dir() {
            walk(&path, depth + 1, found);
        } else if is_video(&path) {
            found.entry(dir.to_path_buf()).or_default().push(path);
        }
    }
}

/// Every video under `root` (subfolders too), sorted, so episodes stay in order.
pub fn video_files(root: &Path) -> Vec<PathBuf> {
    let mut found = BTreeMap::new();
    walk(root, 0, &mut found);
    let mut files: Vec<PathBuf> = found.into_values().flatten().collect();
    files.sort();
    files
}

/// Folders with videos in them. Slow on big phones: run it on a thread.
/// (`FoundFolder::songs` is the number of videos here.)
pub fn scan_folders() -> Vec<FoundFolder> {
    let mut found = BTreeMap::new();
    for root in video_roots() {
        walk(&root, 0, &mut found);
    }
    let known = store::read(|c| {
        c.prepare("SELECT location FROM videos WHERE origin = 'imported'")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<std::collections::HashSet<String>>>()
    })
    .unwrap_or_default();
    found
        .into_iter()
        .map(|(path, files)| FoundFolder {
            added: files.iter().filter(|f| known.contains(&f.display().to_string())).count() as u32,
            songs: files.len() as u32,
            path,
        })
        .collect()
}

// ---------- adding videos ----------

fn new_id(seed: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in seed.bytes() {
        hash = (hash ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    format!("vid-{hash:016x}")
}

/// "Il commissario - S01E03.mp4" → "Il commissario - S01E03"
pub fn title_from_file(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().replace(['_', '.'], " ").trim().to_string()).unwrap_or_default()
}

/// The subtitles next to a video: same name with .srt/.vtt, or with an
/// Italian tag (.it.srt, .ita.srt, .italian.srt).
pub fn find_subtitles(video: &Path) -> Option<PathBuf> {
    let dir = video.parent()?;
    let stem = video.file_stem()?.to_string_lossy().to_string();
    for tag in ["", ".it", ".ita", ".italian", ".IT", ".ITA"] {
        for ext in ["srt", "vtt", "SRT", "VTT"] {
            let p = dir.join(format!("{stem}{tag}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Add every video under `folder` that isn't in the library yet. Returns how
/// many were added.
pub fn add_folder(folder: &Path) -> u32 {
    let mut added = 0;
    for path in video_files(folder) {
        let location = path.display().to_string();
        let subs = find_subtitles(&path);
        let cues = subs.as_ref().and_then(|s| std::fs::read_to_string(s).ok()).map(|t| parse_subtitles(&t)).unwrap_or_default();
        let title = title_from_file(&path);
        let ok = store::write(|tx| add_video(tx, &location, &title, subs.as_deref(), &cues)).unwrap_or(false);
        if ok {
            added += 1;
        }
    }
    added
}

fn add_video(tx: &Transaction, location: &str, title: &str, subs: Option<&Path>, cues: &[Cue]) -> Result<bool> {
    let exists: Option<String> =
        tx.query_row("SELECT id FROM videos WHERE origin = 'imported' AND location = ?1", params![location], |r| r.get(0)).optional()?;
    if exists.is_some() {
        return Ok(false);
    }
    let id = new_id(location);
    let at: String = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO videos (id, title, origin, location, subtitle_location, processing, created_at)
         VALUES (?1, ?2, 'imported', ?3, ?4, ?5, ?6)",
        params![
            id,
            title,
            location,
            subs.map(|p| p.display().to_string()),
            if subs.is_some() { "subtitles" } else { "none" },
            at
        ],
    )?;
    if !cues.is_empty() {
        link_words(tx, &id, &all_text(cues))?;
    }
    Ok(true)
}

/// Take a video's words, scores and pasted subtitles out of the app (the
/// video's own row is deleted by library::delete_video).
pub fn forget(tx: &Transaction, id: &str) -> Result<()> {
    tx.execute("DELETE FROM media_terms WHERE media_type = 'video' AND media_id = ?1", params![id])?;
    tx.execute("DELETE FROM exposure_sources WHERE source_type = 'video' AND source_id = ?1", params![id])?;
    tx.execute("DELETE FROM meta WHERE key = ?1", params![score_key(id)])?;
    if let Some(dir) = own_folder(id) {
        let _ = std::fs::remove_dir_all(dir);
    }
    Ok(())
}

// ---------- subtitles ----------

/// One subtitle line on screen from `start_ms` to `end_ms`. Pasted text with
/// no times has 0/0.
#[derive(Clone, PartialEq, Debug)]
pub struct Cue {
    pub start_ms: u32,
    pub end_ms: u32,
    pub text: String,
}

/// 00:01:02,500 or 00:01:02.500 or 01:02.500 → ms
fn parse_time(s: &str) -> Option<u32> {
    let s = s.trim().replace(',', ".");
    let (main, frac) = s.split_once('.').unwrap_or((&s, "0"));
    let parts: Vec<u32> = main.split(':').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    let secs = match parts.as_slice() {
        [h, m, s] => h * 3600 + m * 60 + s,
        [m, s] => m * 60 + s,
        _ => return None,
    };
    let frac: String = frac.chars().take(3).collect();
    let ms: u32 = format!("{frac:0<3}").parse().ok()?;
    Some(secs * 1000 + ms)
}

/// Without <i>, {\an8} and similar marks.
fn clean_line(s: &str) -> String {
    let mut out = String::new();
    let mut skip_until: Option<char> = None;
    for c in s.chars() {
        match skip_until {
            Some(end) if c == end => skip_until = None,
            Some(_) => {}
            None if c == '<' => skip_until = Some('>'),
            None if c == '{' => skip_until = Some('}'),
            None => out.push(c),
        }
    }
    out.trim().trim_start_matches('-').trim().to_string()
}

/// SRT, WebVTT, or plain text (one line per line, no times).
pub fn parse_subtitles(text: &str) -> Vec<Cue> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut cues = Vec::new();
    let mut timed = false;
    for block in text.split("\n\n") {
        let lines: Vec<&str> = block.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let Some(at) = lines.iter().position(|l| l.contains("-->")) else { continue };
        let (a, b) = lines[at].split_once("-->").unwrap_or(("", ""));
        // WebVTT can put settings after the end time: "00:01.000 --> 00:04.000 line:90%"
        let b = b.split_whitespace().next().unwrap_or("");
        if let (Some(start_ms), Some(end_ms)) = (parse_time(a), parse_time(b)) {
            let words: Vec<String> = lines[at + 1..].iter().map(|l| clean_line(l)).filter(|l| !l.is_empty()).collect();
            if !words.is_empty() {
                timed = true;
                cues.push(Cue { start_ms, end_ms, text: words.join(" ") });
            }
        }
    }
    if timed {
        cues.sort_by_key(|c| c.start_ms);
        return cues;
    }
    // no times: a transcript
    text.lines()
        .map(clean_line)
        .filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("WEBVTT"))
        .map(|text| Cue { start_ms: 0, end_ms: 0, text })
        .collect()
}

pub fn all_text(cues: &[Cue]) -> String {
    cues.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n")
}

/// The cue on screen at `ms`, if any.
pub fn cue_at(cues: &[Cue], ms: u32) -> Option<usize> {
    cues.iter().position(|c| c.start_ms <= ms && ms < c.end_ms)
}

fn own_folder(id: &str) -> Option<PathBuf> {
    app_data_dir().map(|d| d.join("media").join("video").join(id))
}

/// A video's subtitles: its .srt/.vtt, or what was pasted.
pub fn load_cues(id: &str) -> Vec<Cue> {
    let path: Option<String> = store::read(|c| {
        c.query_row("SELECT subtitle_location FROM videos WHERE id = ?1", params![id], |r| r.get(0)).optional().map(Option::flatten)
    })
    .flatten();
    path.and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse_subtitles(&t)).unwrap_or_default()
}

/// Save pasted subtitles or a transcript for a video (file or link), and link
/// its words. Returns how many lines it had.
pub fn save_pasted(id: &str, text: &str) -> Result<usize, String> {
    let cues = parse_subtitles(text);
    if cues.is_empty() {
        return Ok(0);
    }
    let dir = own_folder(id).ok_or("no app folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("subtitles.srt");
    std::fs::write(&file, text).map_err(|e| e.to_string())?;
    let location = file.display().to_string();
    let words = all_text(&cues);
    store::write(|tx| {
        tx.execute(
            "UPDATE videos SET subtitle_location = ?1, processing = 'subtitles' WHERE id = ?2",
            params![location, id],
        )?;
        link_words(tx, id, &words)
    });
    Ok(cues.len())
}

// ---------- words ----------

/// The episode's words that the app knows, linked to the video.
fn link_words(tx: &Transaction, id: &str, text: &str) -> Result<()> {
    tx.execute("DELETE FROM media_terms WHERE media_type = 'video' AND media_id = ?1", params![id])?;
    let counts = crate::library::word_counts(text, &std::collections::HashSet::new());
    if !crate::songs::looks_italian(&counts) {
        return Ok(());
    }
    for (word, count) in counts {
        if let Some(term) = term_for(tx, &word)? {
            tx.execute(
                "INSERT INTO media_terms (media_type, media_id, term_id, occurrences) VALUES ('video', ?1, ?2, ?3)
                 ON CONFLICT(media_type, media_id, term_id) DO UPDATE SET occurrences = occurrences + excluded.occurrences",
                params![id, term, count],
            )?;
        }
    }
    Ok(())
}

fn term_for(conn: &Connection, word: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT id FROM terms WHERE normalized = ?1 AND type = 'word' ORDER BY COALESCE(frequency_rank, 999999) LIMIT 1",
        params![word],
        |r| r.get(0),
    )
    .optional()
}

/// The words of the subtitle lines you just heard, saved as exposure for
/// this video. Exposure never counts as practice.
pub fn record_heard(id: &str, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    let counts = crate::library::word_counts(text, &std::collections::HashSet::new());
    if !crate::songs::looks_italian(&counts) {
        return;
    }
    store::write(|tx| {
        let at: String = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))?;
        for (word, n) in &counts {
            let Some(term) = term_for(tx, word)? else { continue };
            tx.execute(
                "INSERT INTO exposure (term_id, times, first_at, last_at) VALUES (?1, ?2, ?3, ?3)
                 ON CONFLICT(term_id) DO UPDATE SET times = times + excluded.times, last_at = excluded.last_at",
                params![term, n, at],
            )?;
            tx.execute(
                "INSERT INTO exposure_sources (term_id, source_type, source_id, times, last_at) VALUES (?1, 'video', ?2, ?3, ?4)
                 ON CONFLICT(term_id, source_type, source_id) DO UPDATE SET times = times + excluded.times, last_at = excluded.last_at",
                params![term, id, n, at],
            )?;
        }
        Ok(())
    });
}

/// One word of an episode, with where you stand on it.
#[derive(Clone, PartialEq, Debug)]
pub struct EpisodeWord {
    pub term_id: String,
    pub text: String,
    /// how often the episode says it
    pub count: u32,
    /// how often you've heard it in this episode (listening along)
    pub heard: u32,
    /// 'locked' (new to you), 'familiar' or 'mastered'
    pub status: String,
}

/// An episode's words against your Vault.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct EpisodeReport {
    pub words: Vec<EpisodeWord>,
    /// 0–100: of all the times a word is said, how many are words you know
    /// (familiar or mastered)
    pub understood: u32,
    /// your first score for this episode, and the latest saved
    pub first: Option<u32>,
    pub last: Option<u32>,
    pub watches: u32,
}

impl EpisodeReport {
    pub fn new_words(&self) -> Vec<&EpisodeWord> {
        self.words.iter().filter(|w| w.status == "locked").collect()
    }
    pub fn learning(&self) -> Vec<&EpisodeWord> {
        self.words.iter().filter(|w| w.status == "familiar").collect()
    }
    pub fn known(&self) -> Vec<&EpisodeWord> {
        self.words.iter().filter(|w| w.status == "mastered").collect()
    }
    pub fn heard_total(&self) -> u32 {
        self.words.iter().filter(|w| w.heard > 0).count() as u32
    }
}

/// Share of word uses you understand: familiar and mastered words count.
pub fn understood_share(words: &[EpisodeWord]) -> u32 {
    let total: u32 = words.iter().map(|w| w.count).sum();
    if total == 0 {
        return 0;
    }
    let known: u32 = words.iter().filter(|w| w.status != "locked").map(|w| w.count).sum();
    ((known as f64 / total as f64) * 100.0).round() as u32
}

pub fn report(conn: &Connection, id: &str) -> Result<EpisodeReport> {
    let words: Vec<EpisodeWord> = conn
        .prepare(
            "SELECT m.term_id, t.text, m.occurrences, COALESCE(e.times, 0), COALESCE(p.status, 'locked')
             FROM media_terms m
             JOIN terms t ON t.id = m.term_id
             LEFT JOIN term_progress p ON p.term_id = m.term_id
             LEFT JOIN exposure_sources e ON e.term_id = m.term_id AND e.source_type = 'video' AND e.source_id = m.media_id
             WHERE m.media_type = 'video' AND m.media_id = ?1
             ORDER BY m.occurrences DESC, t.text",
        )?
        .query_map(params![id], |r| {
            Ok(EpisodeWord { term_id: r.get(0)?, text: r.get(1)?, count: r.get::<_, i64>(2)? as u32, heard: r.get::<_, i64>(3)? as u32, status: r.get(4)? })
        })?
        .collect::<Result<_>>()?;
    let history = scores(conn, id)?;
    Ok(EpisodeReport {
        understood: understood_share(&words),
        first: history.first().copied(),
        last: history.last().copied(),
        watches: history.len() as u32,
        words,
    })
}

fn score_key(id: &str) -> String {
    format!("episode_scores:{id}")
}

fn scores(conn: &Connection, id: &str) -> Result<Vec<u32>> {
    let raw: Option<String> = conn.query_row("SELECT value FROM meta WHERE key = ?1", params![score_key(id)], |r| r.get(0)).optional()?;
    Ok(raw.and_then(|j| serde_json::from_str::<Vec<u32>>(&j).ok()).unwrap_or_default())
}

/// After a watch: remember today's score for this episode (at most 50 kept).
pub fn save_score(id: &str) {
    store::write(|tx| {
        let r = report(tx, id)?;
        if r.words.is_empty() {
            return Ok(());
        }
        let mut list = scores(tx, id)?;
        list.push(r.understood);
        if list.len() > 50 {
            list.remove(1); // keep the first one
        }
        tx.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![score_key(id), serde_json::to_string(&list).unwrap_or_else(|_| "[]".into())],
        )?;
        Ok(())
    });
}

/// The latest score of every episode that has one: (video id, %).
pub fn latest_scores(conn: &Connection) -> Result<BTreeMap<String, u32>> {
    let mut out = BTreeMap::new();
    let mut q = conn.prepare("SELECT key, value FROM meta WHERE key LIKE 'episode_scores:%'")?;
    let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (key, value) = row?;
        if let Some(last) = serde_json::from_str::<Vec<u32>>(&value).ok().and_then(|v| v.last().copied()) {
            out.insert(key.trim_start_matches("episode_scores:").to_string(), last);
        }
    }
    Ok(out)
}

/// Put an episode's new words (most said first, at most 15) into the
/// Vault's "Up next". Returns how many.
pub fn add_new_words(id: &str) -> usize {
    store::write(|tx| {
        let r = report(tx, id)?;
        let ids: Vec<String> = r.new_words().iter().take(15).map(|w| w.term_id.clone()).collect();
        crate::vault_news::add_up_next(tx, &ids)?;
        Ok(ids.len())
    })
    .unwrap_or(0)
}

// ---------- playing ----------

pub fn video_url(id: &str) -> String {
    format!("/videos/{id}")
}

fn video_path(id: &str) -> Option<String> {
    store::read(|c| c.query_row("SELECT location FROM videos WHERE id = ?1 AND origin = 'imported'", params![id], |r| r.get(0)).optional())
        .flatten()
}

fn content_type(path: &str) -> &'static str {
    match Path::new(path).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("mp4") | Some("m4v") => "video/mp4",
        Some("webm") => "video/webm",
        // Android's web player has no "x-matroska" type, but its WebM
        // reader is a Matroska reader: MKV files (H.264/VP9 + AAC/Opus) play
        // when served as WebM. AC3/DTS sound inside an MKV won't.
        Some("mkv") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("3gp") => "video/3gpp",
        _ => "application/octet-stream",
    }
}

/// The bytes for a request to /videos/<id>, in pieces ("Range") so the
/// player can seek. Returns (status, headers, body).
pub fn serve_video(uri_path: &str, range: Option<&str>) -> (u16, Vec<(String, String)>, Vec<u8>) {
    use std::io::{Read, Seek, SeekFrom};
    let id = uri_path.trim_start_matches('/').trim_start_matches("videos/");
    let Some(path) = video_path(id) else { return (404, Vec::new(), Vec::new()) };
    let Ok(mut file) = std::fs::File::open(&path) else { return (404, Vec::new(), Vec::new()) };
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut headers = vec![
        ("Content-Type".to_string(), content_type(&path).to_string()),
        ("Accept-Ranges".to_string(), "bytes".to_string()),
    ];
    // without a range: just the first piece, as a range, so a big film is never read whole
    let wanted = range
        .and_then(|r| r.strip_prefix("bytes="))
        .and_then(|r| {
            let (a, b) = r.split_once('-')?;
            let start: u64 = a.trim().parse().ok()?;
            let end: u64 = b.trim().parse().unwrap_or(size.saturating_sub(1));
            Some((start, end))
        })
        .unwrap_or((0, size.saturating_sub(1)));
    let (start, end) = (wanted.0, wanted.1.min(size.saturating_sub(1)).min(wanted.0 + 2 * 1024 * 1024 - 1));
    if start >= size {
        headers.push(("Content-Range".to_string(), format!("bytes */{size}")));
        return (416, headers, Vec::new());
    }
    let mut body = vec![0u8; (end - start + 1) as usize];
    if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut body).is_err() {
        return (500, headers, Vec::new());
    }
    headers.push(("Content-Range".to_string(), format!("bytes {start}-{end}/{size}")));
    headers.push(("Content-Length".to_string(), body.len().to_string()));
    (206, headers, body)
}

/// Serves /videos/<id> to the page's <video> player. Call in the player.
pub fn use_video_server() {
    use dioxus::mobile as host;
    host::use_asset_handler("videos", |request, responder| {
        let range = request.headers().get("range").and_then(|v| v.to_str().ok()).map(String::from);
        let path = request.uri().path().to_string();
        std::thread::spawn(move || {
            let (status, headers, body) = serve_video(&path, range.as_deref());
            let mut response = host::wry::http::Response::builder().status(status);
            for (name, value) in headers {
                response = response.header(name, value);
            }
            match response.body(body) {
                Ok(r) => responder.respond(r),
                Err(e) => eprintln!("videos: {e}"),
            }
        });
    });
}

/// Which cues have gone by: their indexes, so each is counted once a watch.
#[derive(Default, Clone, PartialEq)]
pub struct Heard(pub BTreeSet<usize>);

impl Heard {
    /// Cues that ended before `ms` and weren't counted yet: their text.
    pub fn take_new(&mut self, cues: &[Cue], ms: u32) -> String {
        let mut text = Vec::new();
        for (i, c) in cues.iter().enumerate() {
            if c.end_ms > 0 && c.end_ms <= ms && c.end_ms + 60_000 > ms && self.0.insert(i) {
                text.push(c.text.as_str());
            }
        }
        text.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_srt_and_vtt() {
        let srt = "1\n00:00:01,000 --> 00:00:03,500\n<i>Ciao, come stai?</i>\n\n2\n00:00:04,000 --> 00:00:06,000\n- Bene, grazie.\n- E tu?\n";
        let cues = parse_subtitles(srt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0], Cue { start_ms: 1000, end_ms: 3500, text: "Ciao, come stai?".into() });
        assert_eq!(cues[1].text, "Bene, grazie. E tu?");
        assert_eq!(cue_at(&cues, 2000), Some(0));
        assert_eq!(cue_at(&cues, 3700), None);

        let vtt = "WEBVTT\n\n00:01.000 --> 00:02.000 line:90%\n{\\an8}Dove vai?\n";
        let cues = parse_subtitles(vtt);
        assert_eq!(cues, vec![Cue { start_ms: 1000, end_ms: 2000, text: "Dove vai?".into() }]);

        let plain = parse_subtitles("Ciao a tutti\n\nOggi parliamo di cucina");
        assert_eq!(plain.len(), 2);
        assert_eq!(plain[0].end_ms, 0);
    }

    #[test]
    fn each_line_is_heard_once() {
        let cues = parse_subtitles("1\n00:00:01,000 --> 00:00:02,000\nuno\n\n2\n00:00:03,000 --> 00:00:04,000\ndue\n");
        let mut heard = Heard::default();
        assert_eq!(heard.take_new(&cues, 2500), "uno");
        assert_eq!(heard.take_new(&cues, 2600), "");
        assert_eq!(heard.take_new(&cues, 5000), "due");
        // jumping far ahead doesn't count what you skipped
        let mut skipper = Heard::default();
        let long = parse_subtitles("1\n00:00:01,000 --> 00:00:02,000\nuno\n");
        assert_eq!(skipper.take_new(&long, 120_000), "");
    }

    #[test]
    fn understood_counts_how_often_words_are_said() {
        let w = |s: &str, n: u32| EpisodeWord { term_id: s.into(), text: s.into(), count: n, heard: 0, status: s.into() };
        assert_eq!(understood_share(&[w("mastered", 6), w("familiar", 2), w("locked", 2)]), 80);
        assert_eq!(understood_share(&[]), 0);
    }

    #[test]
    fn finds_subtitles_next_to_the_video() {
        let dir = std::env::temp_dir().join(format!("subs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let v = dir.join("Episodio 1.mp4");
        std::fs::write(&v, b"").unwrap();
        assert_eq!(find_subtitles(&v), None);
        std::fs::write(dir.join("Episodio 1.it.srt"), b"").unwrap();
        assert_eq!(find_subtitles(&v), Some(dir.join("Episodio 1.it.srt")));
        assert_eq!(title_from_file(&dir.join("Il_commissario.S01E03.mp4")), "Il commissario S01E03");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
