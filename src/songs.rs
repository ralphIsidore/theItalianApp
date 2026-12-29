//! Your own music: find it on the phone, add whole folders, and get timed
//! lyrics that follow the song (like YouTube Music).
//!
//! Songs stay where they are; the app stores their path (a `sounds` row,
//! kind 'song_audio') and a `songs` row with the tags (title, artist, length).
//!
//! Lyrics, first match wins:
//! 1. a `.lrc` file next to the song (same name), timed;
//! 2. lyrics inside the file's tags (timed if they're in LRC form);
//! 3. LRCLIB (lrclib.net), a free open lyrics database, timed when it can be.
//!    * Fine for personal use. The lyrics belong to their publishers: licence
//!    them (e.g. Musixmatch) or remove this before selling the app. See REVISIT.md.
//! 4. Whisper on the phone (next step: not wired up yet);
//! and any plain lyrics can be timed by tapping along ("Sync by tapping").
//!
//! Lyrics are saved as media/music/<id>/lyrics.json, and their words are
//! linked to the song (media_terms 'song'). Nothing goes to the Vault by
//! itself: the player's "Learn this song's new words" button sends up to 15
//! of them to "Up next" when you choose (add_new_words).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension, Result, Transaction};
use serde_json::{json, Value};

use crate::state::app_data_dir;
use crate::store;

/// File types the phone's player can play.
pub const AUDIO_EXTS: [&str; 8] = ["mp3", "m4a", "aac", "flac", "ogg", "opus", "wav", "amr"];

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

// ---------- finding music ----------

/// Where music usually lives.
pub fn music_roots() -> Vec<PathBuf> {
    #[cfg(target_os = "android")]
    let base = vec![PathBuf::from("/storage/emulated/0")];
    #[cfg(not(target_os = "android"))]
    let base: Vec<PathBuf> = std::env::var_os("HOME").map(PathBuf::from).into_iter().collect();
    let mut out = Vec::new();
    for b in base {
        for name in ["Music", "Download", "Downloads", "Podcasts", "Audiobooks", "Recordings"] {
            let p = b.join(name);
            if p.is_dir() {
                out.push(p);
            }
        }
    }
    out
}

/// A folder holding music: its path and how many songs are in it (not counting subfolders).
#[derive(Clone, PartialEq, Debug)]
pub struct FoundFolder {
    pub path: PathBuf,
    pub songs: u32,
    /// how many of them are in the library already
    pub added: u32,
}

impl FoundFolder {
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| self.path.display().to_string())
    }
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
        } else if is_audio(&path) {
            found.entry(dir.to_path_buf()).or_default().push(path);
        }
    }
}

/// Every audio file under `root` (subfolders too), sorted.
pub fn audio_files(root: &Path) -> Vec<PathBuf> {
    let mut found = BTreeMap::new();
    walk(root, 0, &mut found);
    let mut files: Vec<PathBuf> = found.into_values().flatten().collect();
    files.sort();
    files
}

/// Folders with music in them, under the usual places. Slow on big phones:
/// run it on a thread.
pub fn scan_folders() -> Vec<FoundFolder> {
    let mut found = BTreeMap::new();
    for root in music_roots() {
        walk(&root, 0, &mut found);
    }
    let known = store::read(|c| {
        c.prepare("SELECT location FROM sounds WHERE kind = 'song_audio'")?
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

// ---------- adding songs ----------

/// What a song file's tags say.
#[derive(Clone, Default, Debug)]
pub struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub duration_sec: Option<f64>,
    pub lyrics: Option<String>,
}

/// Read a file's tags (title, artist, length, lyrics).
pub fn read_tags(path: &Path) -> Tags {
    use lofty::prelude::*;
    use lofty::tag::ItemKey;
    let Ok(file) = lofty::read_from_path(path) else { return Tags::default() };
    let duration = file.properties().duration().as_secs_f64();
    let tag = file.primary_tag().or_else(|| file.first_tag());
    Tags {
        title: tag.and_then(|t| t.title().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()),
        artist: tag.and_then(|t| t.artist().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()),
        duration_sec: (duration > 0.0).then_some(duration),
        lyrics: tag.and_then(|t| t.get_string(ItemKey::Lyrics).map(String::from)).filter(|s| !s.trim().is_empty()),
    }
}

/// A title from the file name: "03 - Volare.mp3" → "Volare".
pub fn title_from_file(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let trimmed = stem.trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ' || c == '-' || c == '.' || c == '_');
    let t = trimmed.replace('_', " ");
    if t.trim().is_empty() { stem } else { t.trim().to_string() }
}

fn new_id(seed: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in seed.bytes() {
        hash = (hash ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    format!("song-{hash:016x}")
}

/// Add every song under `folder` (subfolders too) that isn't in the library
/// yet. Returns how many were added.
pub fn add_folder(folder: &Path) -> u32 {
    let files = audio_files(folder);
    let mut added = 0;
    for path in files {
        let location = path.display().to_string();
        let tags = read_tags(&path);
        let ok = store::write(|tx| add_song(tx, &location, &tags, &title_from_file(&path))).unwrap_or(false);
        if ok {
            added += 1;
        }
    }
    added
}

/// One song into the library (nothing if it's there already).
fn add_song(tx: &Transaction, location: &str, tags: &Tags, fallback_title: &str) -> Result<bool> {
    let exists: Option<String> = tx
        .query_row("SELECT id FROM sounds WHERE kind = 'song_audio' AND location = ?1", params![location], |r| r.get(0))
        .optional()?;
    if exists.is_some() {
        return Ok(false);
    }
    let id = new_id(location);
    let sound_id = format!("snd-{id}");
    let at: String = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO sounds (id, location, location_kind, kind, duration_sec, added_at) VALUES (?1, ?2, 'local', 'song_audio', ?3, ?4)",
        params![sound_id, location, tags.duration_sec, at],
    )?;
    tx.execute(
        "INSERT INTO songs (id, title, artist, origin, folder, audio_sound_id, duration_sec, created_at)
         VALUES (?1, ?2, ?3, 'imported', ?4, ?5, ?6, ?7)",
        params![
            id,
            tags.title.clone().unwrap_or_else(|| fallback_title.to_string()),
            tags.artist,
            format!("media/music/{id}/"),
            sound_id,
            tags.duration_sec,
            at
        ],
    )?;
    Ok(true)
}

// ---------- the library ----------

#[derive(Clone, PartialEq, Debug)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration_sec: Option<f64>,
    pub position_sec: f64,
    /// the file on the phone
    pub path: String,
    pub has_lyrics: bool,
    /// the folder it was added from (for grouping)
    pub folder_name: String,
    /// 'imported' (your files) or 'generated' (Made for you)
    pub origin: String,
    /// in your Liked songs (music_library.rs fills this in)
    pub liked: bool,
}

impl Song {
    /// Has a sound to play (a Made for you song may be lyrics only).
    pub fn playable(&self) -> bool {
        !self.path.is_empty()
    }
}

pub fn library(conn: &Connection) -> Result<Vec<Song>> {
    conn.prepare(
        "SELECT s.id, s.title, s.artist, s.duration_sec, s.position_sec, a.location, s.lyrics_location IS NOT NULL
         FROM songs s JOIN sounds a ON a.id = s.audio_sound_id
         WHERE s.origin = 'imported'
         ORDER BY COALESCE(s.artist, ''), s.title",
    )?
    .query_map([], |r| {
        let path: String = r.get(5)?;
        Ok(Song {
            id: r.get(0)?,
            title: r.get(1)?,
            artist: r.get(2)?,
            duration_sec: r.get(3)?,
            position_sec: r.get(4)?,
            folder_name: Path::new(&path)
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            path,
            has_lyrics: r.get(6)?,
            origin: "imported".into(),
            liked: false,
        })
    })?
    .collect()
}

/// Every song: your files and the ones made for you (sung or not yet),
/// newest made-for-you first, then your files by artist.
pub fn all_songs(conn: &Connection) -> Result<Vec<Song>> {
    let mut made: Vec<Song> = conn
        .prepare(
            "SELECT s.id, s.title, s.artist, s.duration_sec, s.position_sec, COALESCE(a.location, ''), s.lyrics_location IS NOT NULL
             FROM songs s LEFT JOIN sounds a ON a.id = s.audio_sound_id
             WHERE s.origin = 'generated'
             ORDER BY s.created_at DESC",
        )?
        .query_map([], |r| {
            Ok(Song {
                id: r.get(0)?,
                title: r.get(1)?,
                artist: r.get(2)?,
                duration_sec: r.get(3)?,
                position_sec: r.get(4)?,
                path: r.get(5)?,
                has_lyrics: r.get(6)?,
                folder_name: String::new(),
                origin: "generated".into(),
                liked: false,
            })
        })?
        .collect::<Result<_>>()?;
    made.extend(library(conn)?);
    Ok(made)
}

pub fn song_path(id: &str) -> Option<String> {
    store::read(|c| {
        c.query_row(
            "SELECT a.location FROM songs s JOIN sounds a ON a.id = s.audio_sound_id WHERE s.id = ?1",
            params![id],
            |r| r.get(0),
        )
        .optional()
    })
    .flatten()
}

pub fn save_position(id: &str, sec: f64) {
    store::write(|tx| {
        tx.execute("UPDATE songs SET position_sec = ?1 WHERE id = ?2", params![sec, id])?;
        Ok(())
    });
}

pub fn mark_played(id: &str) {
    store::write(|tx| {
        tx.execute(
            "UPDATE songs SET times_played = times_played + 1, last_played_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    });
}

/// Take a song out of the library (the file stays on the phone).
/// Take a song out of the app, and everything it added:
/// * its words leave the Vault's "Up next" and waiting list, unless another
///   song, book or story also uses them. Words you've already started
///   practising stay, since that progress is yours;
/// * its word links, saved lyrics and play history.
/// The music file itself stays on the phone, untouched.
pub fn remove(id: &str) {
    store::write(|tx| {
        // the song's words that nothing else uses
        let only_here: Vec<String> = {
            let mut q = tx.prepare(
                "SELECT m.term_id FROM media_terms m
                 WHERE m.media_type = 'song' AND m.media_id = ?1
                   AND NOT EXISTS (SELECT 1 FROM media_terms o
                                   WHERE o.term_id = m.term_id
                                     AND NOT (o.media_type = 'song' AND o.media_id = ?1))",
            )?;
            let rows = q.query_map(params![id], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>>>()?
        };
        crate::vault_news::forget_up_next(tx, &only_here)?;

        let sound: Option<String> =
            tx.query_row("SELECT audio_sound_id FROM songs WHERE id = ?1", params![id], |r| r.get(0)).optional()?.flatten();
        tx.execute("DELETE FROM media_terms WHERE media_type = 'song' AND media_id = ?1", params![id])?;
        tx.execute("DELETE FROM term_sources WHERE source_type = 'song' AND source_id = ?1", params![id])?;
        tx.execute("DELETE FROM exposure_sources WHERE source_type = 'song' AND source_id = ?1", params![id])?;
        crate::music_library::forget_song(tx, id)?;
        tx.execute("DELETE FROM songs WHERE id = ?1", params![id])?;
        if let Some(s) = sound {
            tx.execute("DELETE FROM sounds WHERE id = ?1", params![s])?;
        }
        Ok(())
    });
    // its saved lyrics (the app's own copy, not the song's files)
    if let Some(dir) = lyrics_file(id).and_then(|f| f.parent().map(Path::to_path_buf)) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

// ---------- lyrics ----------

/// One lyric line, with its start time when the lyrics are timed.
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub ms: Option<u32>,
    pub text: String,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    /// where they came from: "file", "tags", "lrclib", "pasted", "tapped", "whisper"
    pub source: String,
}

impl Lyrics {
    pub fn synced(&self) -> bool {
        !self.lines.is_empty() && self.lines.iter().filter(|l| !l.text.is_empty()).all(|l| l.ms.is_some())
    }

    /// The line playing at `ms` (the last one that has started).
    pub fn line_at(&self, ms: u32) -> Option<usize> {
        let mut at = None;
        for (i, l) in self.lines.iter().enumerate() {
            match l.ms {
                Some(t) if t <= ms => at = Some(i),
                Some(_) => break,
                None => {}
            }
        }
        at
    }
}

/// "[01:23.45]" → 83450 ms.
fn parse_stamp(s: &str) -> Option<u32> {
    let (m, rest) = s.split_once(':')?;
    let minutes: u32 = m.trim().parse().ok()?;
    let seconds: f64 = rest.trim().parse().ok()?;
    Some(minutes * 60_000 + (seconds * 1000.0).round() as u32)
}

/// Read LRC text ("[00:12.34] line"), or plain lines if it has no times.
pub fn parse_lrc(text: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let inside = &rest[1..end];
            match parse_stamp(inside) {
                Some(ms) => stamps.push(ms),
                // [ar:Artist], [ti:Title] … are tags, not lines
                None if inside.contains(':') => stamps.push(u32::MAX),
                None => break,
            }
            rest = rest[end + 1..].trim();
        }
        // word-timing marks like <00:12.34> are dropped
        let mut clean = String::new();
        let mut skip = false;
        for c in rest.chars() {
            match c {
                '<' => skip = true,
                '>' if skip => skip = false,
                _ if !skip => clean.push(c),
                _ => {}
            }
        }
        let clean = clean.trim().to_string();
        if stamps.is_empty() {
            if !clean.is_empty() {
                lines.push(Line { ms: None, text: clean });
            }
        } else {
            for ms in stamps.into_iter().filter(|m| *m != u32::MAX) {
                lines.push(Line { ms: Some(ms), text: clean.clone() });
            }
        }
    }
    if lines.iter().any(|l| l.ms.is_some()) {
        lines.retain(|l| l.ms.is_some());
        lines.sort_by_key(|l| l.ms);
    }
    lines
}

fn lyrics_file(id: &str) -> Option<PathBuf> {
    app_data_dir().map(|d| d.join("media").join("music").join(id).join("lyrics.json"))
}

/// Saved lyrics for a song.
pub fn load_lyrics(id: &str) -> Option<Lyrics> {
    let text = std::fs::read_to_string(lyrics_file(id)?).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some(Lyrics {
        source: v["source"].as_str().unwrap_or("").to_string(),
        lines: v["lines"]
            .as_array()?
            .iter()
            .map(|l| Line { ms: l["ms"].as_u64().map(|m| m as u32), text: l["text"].as_str().unwrap_or("").to_string() })
            .collect(),
    })
}

/// Save lyrics, and link their words to the song (Vault).
pub fn save_lyrics(id: &str, lyrics: &Lyrics) -> Result<(), String> {
    let path = lyrics_file(id).ok_or("no app folder")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let lines: Vec<Value> = lyrics.lines.iter().map(|l| json!({ "ms": l.ms, "text": l.text })).collect();
    let body = serde_json::to_string(&json!({ "source": lyrics.source, "lines": lines })).map_err(|e| e.to_string())?;
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    let text: String = lyrics.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
    store::write(|tx| {
        tx.execute("UPDATE songs SET lyrics_location = ?1 WHERE id = ?2", params![format!("media/music/{id}/lyrics.json"), id])?;
        link_words(tx, id, &text)
    });
    Ok(())
}

/// The lyrics' words that the app knows, linked to the song.
fn link_words(tx: &Transaction, song_id: &str, text: &str) -> Result<()> {
    tx.execute("DELETE FROM media_terms WHERE media_type = 'song' AND media_id = ?1", params![song_id])?;
    let names = std::collections::HashSet::new();
    let counts = crate::library::word_counts(text, &names);
    // an English (or other non-Italian) song: nothing goes to the Vault
    if !looks_italian(&counts) {
        return Ok(());
    }
    for (word, count) in counts {
        let term: Option<String> = tx
            .query_row(
                "SELECT id FROM terms WHERE normalized = ?1 AND type = 'word' ORDER BY COALESCE(frequency_rank, 999999) LIMIT 1",
                params![word],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(term) = term {
            tx.execute(
                "INSERT INTO media_terms (media_type, media_id, term_id, occurrences) VALUES ('song', ?1, ?2, ?3)
                 ON CONFLICT(media_type, media_id, term_id) DO UPDATE SET occurrences = occurrences + excluded.occurrences",
                params![song_id, term, count],
            )?;
        }
    }
    // nothing goes to the Vault by itself: you choose, with add_new_words
    Ok(())
}

/// How many of a song's words are new to you (not started yet).
pub fn new_word_count(id: &str) -> u32 {
    store::read(|c| {
        c.query_row(
            "SELECT COUNT(*) FROM media_terms m LEFT JOIN term_progress p ON p.term_id = m.term_id
             WHERE m.media_type = 'song' AND m.media_id = ?1 AND COALESCE(p.status, 'locked') = 'locked'",
            params![id],
            |r| r.get::<_, i64>(0),
        )
    })
    .unwrap_or(0) as u32
}

/// You chose to learn from this song: its new words (most sung first, at
/// most 15) go to the Vault's "Up next". Returns how many.
pub fn add_new_words(id: &str) -> usize {
    store::write(|tx| {
        let ids: Vec<String> = tx
            .prepare(
                "SELECT m.term_id FROM media_terms m LEFT JOIN term_progress p ON p.term_id = m.term_id
                 WHERE m.media_type = 'song' AND m.media_id = ?1 AND COALESCE(p.status, 'locked') = 'locked'
                 ORDER BY m.occurrences DESC LIMIT 15",
            )?
            .query_map(params![id], |r| r.get::<_, String>(0))?
            .collect::<Result<_>>()?;
        crate::vault_news::add_up_next(tx, &ids)?;
        Ok(ids.len())
    })
    .unwrap_or(0)
}

/// Up to five emoji for each lyric line, from the words it uses (their Vault
/// pictures), in order, so you get the idea without English. Little words
/// (articles, prepositions, pronouns, conjunctions) are skipped.
pub fn line_pictures(lines: &[String]) -> Vec<String> {
    let found = store::read(|c| {
        let mut q = c.prepare(
            "SELECT id, root_term_id FROM terms
             WHERE normalized = ?1 AND part_of_speech NOT IN ('article','preposition','pronoun','conjunction')
             ORDER BY COALESCE(frequency_rank, 999999)",
        )?;
        let mut cache: std::collections::HashMap<String, Option<&'static str>> = std::collections::HashMap::new();
        let mut out = Vec::with_capacity(lines.len());
        for line in lines {
            let mut pics: Vec<&'static str> = Vec::new();
            for token in crate::library::tokenize(line) {
                if pics.len() >= 5 {
                    break;
                }
                let pic = match cache.get(&token.word) {
                    Some(p) => *p,
                    None => {
                        let ids: Vec<(String, Option<String>)> =
                            q.query_map(params![token.word], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
                        let p = ids.iter().find_map(|(id, root)| {
                            crate::pictures::picture(id).or_else(|| root.as_deref().and_then(crate::pictures::picture))
                        });
                        cache.insert(token.word.clone(), p);
                        p
                    }
                };
                if let Some(p) = pic {
                    if !pics.contains(&p) {
                        pics.push(p);
                    }
                }
            }
            out.push(pics.concat());
        }
        Ok(out)
    });
    found.unwrap_or_else(|| vec![String::new(); lines.len()])
}

/// Is this song in Italian? Counts very common words that only Italian uses
/// against very common words that only English uses (words both languages
/// spell the same, like "a", "come" or "no", count for neither). Short or
/// unclear lyrics count as Italian.
pub fn looks_italian(counts: &BTreeMap<String, u32>) -> bool {
    const ITALIAN: &[&str] = &[
        "il", "lo", "la", "gli", "le", "di", "che", "non", "un", "una", "per", "con", "del", "della", "mi", "ti", "ci",
        "si", "sono", "sei", "è", "ho", "hai", "ha", "questo", "questa", "tu", "io", "noi", "voi", "anche", "ma", "più",
        "nel", "nella", "al", "alla", "da", "dove", "quando", "cosa", "tutto", "sempre", "mai", "ancora", "amore", "cuore",
    ];
    const ENGLISH: &[&str] = &[
        "the", "and", "you", "i", "my", "your", "to", "of", "it", "is", "that", "this", "with", "for", "on", "we",
        "they", "what", "all", "just", "don't", "dont", "i'm", "im", "be", "can", "love", "baby", "know", "want", "never",
        "when", "oh", "yeah", "like", "got", "so", "but", "are", "was", "will",
    ];
    let italian: u32 = ITALIAN.iter().filter_map(|w| counts.get(*w)).sum();
    let english: u32 = ENGLISH.iter().filter_map(|w| counts.get(*w)).sum();
    if italian + english < 8 {
        return true;
    }
    italian >= english
}

/// Lyrics from the song's own files: an .lrc next to it, or its tags.
pub fn local_lyrics(path: &str) -> Option<Lyrics> {
    let lrc = Path::new(path).with_extension("lrc");
    if let Ok(text) = std::fs::read_to_string(&lrc) {
        let lines = parse_lrc(&text);
        if !lines.is_empty() {
            return Some(Lyrics { lines, source: "file".into() });
        }
    }
    let lines = parse_lrc(&read_tags(Path::new(path)).lyrics?);
    (!lines.is_empty()).then(|| Lyrics { lines, source: "tags".into() })
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn lrclib_get(url: &str) -> Option<Value> {
    let response = ureq::get(url)
        .set("User-Agent", "TheItalianApp/0.1 (personal language-learning app)")
        .call()
        .ok()?;
    serde_json::from_str(&response.into_string().ok()?).ok()
}

fn lyrics_from_lrclib(v: &Value) -> Option<Lyrics> {
    if v["instrumental"].as_bool() == Some(true) {
        return None;
    }
    let text = v["syncedLyrics"].as_str().filter(|s| !s.trim().is_empty()).or_else(|| v["plainLyrics"].as_str())?;
    let lines = parse_lrc(text);
    (!lines.is_empty()).then(|| Lyrics { lines, source: "lrclib".into() })
}

/// Look the song up on LRCLIB (needs the internet). Timed lyrics preferred.
pub fn lrclib_lyrics(title: &str, artist: Option<&str>, duration: Option<f64>) -> Option<Lyrics> {
    let base = "https://lrclib.net/api";
    if let (Some(artist), Some(d)) = (artist, duration) {
        let url = format!(
            "{base}/get?track_name={}&artist_name={}&duration={}",
            encode(title),
            encode(artist),
            d.round() as u64
        );
        if let Some(found) = lrclib_get(&url).as_ref().and_then(lyrics_from_lrclib) {
            if found.synced() {
                return Some(found);
            }
        }
    }
    // search: a timed match close in length first, then anything
    let mut url = format!("{base}/search?track_name={}", encode(title));
    if let Some(a) = artist {
        url.push_str(&format!("&artist_name={}", encode(a)));
    }
    let results = lrclib_get(&url)?;
    let list = results.as_array()?;
    let close = |r: &&Value| match (duration, r["duration"].as_f64()) {
        (Some(d), Some(rd)) => (d - rd).abs() <= 4.0,
        _ => true,
    };
    list.iter()
        .filter(close)
        .find(|r| r["syncedLyrics"].as_str().is_some_and(|s| !s.is_empty()))
        .or_else(|| list.iter().find(|r| r["plainLyrics"].as_str().is_some_and(|s| !s.is_empty())))
        .and_then(lyrics_from_lrclib)
}

/// Find lyrics for a song: its files, then LRCLIB. Saves what it finds.
/// Blocking (network): call it from a thread.
pub fn find_lyrics(song: &Song) -> Option<Lyrics> {
    let found = local_lyrics(&song.path).or_else(|| lrclib_lyrics(&song.title, song.artist.as_deref(), song.duration_sec))?;
    let _ = save_lyrics(&song.id, &found);
    Some(found)
}

/// Pasted lyrics: timed if they're in LRC form, plain otherwise.
pub fn pasted_lyrics(text: &str) -> Lyrics {
    Lyrics { lines: parse_lrc(text), source: "pasted".into() }
}

// ---------- serving songs to the player ----------

/// The page's address for a song's audio (served by `serve_song`).
pub fn song_url(id: &str) -> String {
    format!("/songs/{id}")
}

fn content_type(path: &str) -> &'static str {
    match Path::new(path).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("mp3") => "audio/mpeg",
        Some("m4a") | Some("aac") => "audio/mp4",
        Some("flac") => "audio/flac",
        Some("ogg") | Some("opus") => "audio/ogg",
        Some("wav") => "audio/wav",
        Some("amr") => "audio/amr",
        _ => "application/octet-stream",
    }
}

/// The bytes for a request to /songs/<id>, honouring "Range" so the player
/// can seek without loading the whole file. Returns (status, headers, body).
pub fn serve_song(uri_path: &str, range: Option<&str>) -> (u16, Vec<(String, String)>, Vec<u8>) {
    use std::io::{Read, Seek, SeekFrom};
    let id = uri_path.trim_start_matches('/').trim_start_matches("songs/");
    let Some(path) = song_path(id) else { return (404, Vec::new(), Vec::new()) };
    let Ok(mut file) = std::fs::File::open(&path) else { return (404, Vec::new(), Vec::new()) };
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut headers = vec![
        ("Content-Type".to_string(), content_type(&path).to_string()),
        ("Accept-Ranges".to_string(), "bytes".to_string()),
    ];
    // bytes=start-end (end optional); at most 2 MB a piece
    let wanted = range.and_then(|r| r.strip_prefix("bytes=")).and_then(|r| {
        let (a, b) = r.split_once('-')?;
        let start: u64 = a.trim().parse().ok()?;
        let end: u64 = b.trim().parse().unwrap_or(size.saturating_sub(1));
        Some((start, end.min(size.saturating_sub(1)).min(start + 2 * 1024 * 1024 - 1)))
    });
    match wanted {
        Some((start, end)) if start < size => {
            let mut body = vec![0u8; (end - start + 1) as usize];
            if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut body).is_err() {
                return (500, headers, Vec::new());
            }
            headers.push(("Content-Range".to_string(), format!("bytes {start}-{end}/{size}")));
            headers.push(("Content-Length".to_string(), body.len().to_string()));
            (206, headers, body)
        }
        _ => {
            let mut body = Vec::with_capacity(size as usize);
            let _ = file.read_to_end(&mut body);
            headers.push(("Content-Length".to_string(), body.len().to_string()));
            (200, headers, body)
        }
    }
}

#[cfg(test)]
mod italian_check {
    use super::looks_italian;
    use std::collections::BTreeMap;

    fn counts(text: &str) -> BTreeMap<String, u32> {
        let mut m = BTreeMap::new();
        for w in text.split_whitespace() {
            *m.entry(w.to_lowercase()).or_insert(0) += 1;
        }
        m
    }

    #[test]
    fn tells_italian_from_english() {
        assert!(looks_italian(&counts("non ho paura di te e la notte è ancora lunga, il cuore mi dice che sei qui con me per sempre")));
        assert!(!looks_italian(&counts("i know you want me baby and i just can't stop the love you give to my heart all the time")));
        assert!(looks_italian(&counts("la la la")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_lines_get_their_times() {
        let lines = parse_lrc("[ti:Volare]\n[00:12.50] Penso che un sogno così\n[00:16.00]<00:16.00>Non <00:16.4>ritorni mai più\n");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], Line { ms: Some(12_500), text: "Penso che un sogno così".into() });
        assert_eq!(lines[1].text, "Non ritorni mai più");
        let l = Lyrics { lines, source: "file".into() };
        assert!(l.synced());
        assert_eq!(l.line_at(13_000), Some(0));
        assert_eq!(l.line_at(20_000), Some(1));
        assert_eq!(l.line_at(1_000), None);
    }

    #[test]
    fn plain_lyrics_stay_plain() {
        let lines = parse_lrc("Nel blu dipinto di blu\nFelice di stare lassù");
        assert!(lines.iter().all(|l| l.ms.is_none()));
        assert!(!Lyrics { lines, source: "pasted".into() }.synced());
    }

    #[test]
    fn titles_from_file_names() {
        assert_eq!(title_from_file(Path::new("/x/03 - Volare.mp3")), "Volare");
        assert_eq!(title_from_file(Path::new("/x/nel_blu.flac")), "nel blu");
        assert_eq!(encode("Modugno & Co"), "Modugno%20%26%20Co");
    }
}