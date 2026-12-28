//! The media library: books and video links.
//!
//! Files live in the app's folder (`media/books/<id>/`); SQLite keeps only the
//! index: where each book and chapter is, which words it uses, and how ready
//! the learner is for it.
//!
//! - At launch:   `store::write(|tx| library::reconcile(tx, &root))` drops what was
//!                deleted from the folder and adds folders that have a `book.json`
//!                but no index row.
//! - Import:      `library::import_book(&root, &file_name, &bytes)`
//! - Delete:      `store::write(|tx| library::delete_book(tx, &root, &id))`
//! - Word learned:`store::write(|tx| library::refresh_readiness_for_term(tx, &term_id))`
//! - Video link:  `store::write(|tx| library::add_video_link(tx, &url, None))`
//!
//! `root` is `state::app_data_dir()`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rusqlite::{params, Connection, OptionalExtension, Result, Transaction};
use serde_json::Value;

const SETTINGS_JSON: &str = include_str!("./data/settings.json");
/// Where books live under the app folder (settings.storage.folders.books).
pub const BOOKS_DIR: &str = "media/books";
/// A chapter longer than this many words is split when the text has no headings.
const WORDS_PER_CHUNK: usize = 1500;

fn settings() -> &'static Value {
    static SETTINGS: OnceLock<Value> = OnceLock::new();
    SETTINGS.get_or_init(|| serde_json::from_str(SETTINGS_JSON).unwrap_or(Value::Null))
}

fn now(conn: &Connection) -> Result<String> {
    conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')", [], |r| r.get(0))
}

// ─── Text: chapters and words ──────────────────────────────────────────────

/// One chapter before it is saved.
#[derive(Clone, PartialEq, Debug)]
pub struct ChapterText {
    pub title: Option<String>,
    pub body: String,
}

fn heading(line: &str, markdown: bool) -> Option<String> {
    let t = line.trim();
    if markdown {
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if (1..=2).contains(&hashes) && t[hashes..].starts_with(' ') {
            return Some(t[hashes..].trim().to_string());
        }
        return None;
    }
    let lower = t.to_lowercase();
    let starts = ["capitolo ", "chapter ", "cap. ", "parte "];
    if t.len() <= 80 && starts.iter().any(|s| lower.starts_with(s)) {
        Some(t.to_string())
    } else {
        None
    }
}

/// Split a book into chapters: at `#`/`##` headings for Markdown, at
/// "Capitolo …" / "Chapter …" lines for plain text, else into chunks of about
/// 1,500 words at paragraph breaks. Empty chapters are dropped; a short bit
/// before the first heading (a dedication, a title page) too.
pub fn split_chapters(text: &str, markdown: bool) -> Vec<ChapterText> {
    let text = text.replace("\r\n", "\n");
    let mut chapters: Vec<ChapterText> = Vec::new();
    let mut title: Option<String> = None;
    let mut body = String::new();
    let mut found_heading = false;

    let mut flush = |title: Option<String>, body: &mut String, chapters: &mut Vec<ChapterText>, before_first: bool| {
        let words = body.split_whitespace().count();
        let keep = if before_first { words >= 50 } else { words > 0 };
        if keep {
            chapters.push(ChapterText { title, body: body.trim().to_string() });
        }
        body.clear();
    };

    for line in text.lines() {
        if let Some(h) = heading(line, markdown) {
            flush(title.take(), &mut body, &mut chapters, !found_heading);
            found_heading = true;
            title = Some(h);
        } else {
            body.push_str(line);
            body.push('\n');
        }
    }
    flush(title.take(), &mut body, &mut chapters, false);

    if found_heading {
        return chapters;
    }

    // no headings: chunk by paragraphs
    let mut out = Vec::new();
    let mut chunk = String::new();
    let mut words = 0;
    for para in text.split("\n\n") {
        let n = para.split_whitespace().count();
        if n == 0 {
            continue;
        }
        if words > 0 && words + n > WORDS_PER_CHUNK {
            out.push(ChapterText { title: None, body: chunk.trim().to_string() });
            chunk.clear();
            words = 0;
        }
        chunk.push_str(para.trim());
        chunk.push_str("\n\n");
        words += n;
    }
    if words > 0 {
        out.push(ChapterText { title: None, body: chunk.trim().to_string() });
    }
    out
}

/// Elided forms written out: "dov'" → "dove". Others keep their apostrophe ("l'", "un'").
fn expand_elision(word: &str) -> &str {
    match word {
        "dov'" => "dove",
        "com'" => "come",
        "cos'" => "cosa",
        "c'" => "ci",
        "d'" => "di",
        "m'" => "mi",
        "t'" => "ti",
        "s'" => "si",
        "v'" => "vi",
        "n'" => "ne",
        "all'" => "alla",
        "dall'" => "dalla",
        "dell'" => "della",
        "nell'" => "nella",
        "sull'" => "sulla",
        "quell'" => "quella",
        "quest'" => "questa",
        "anch'" => "anche",
        "buon'" => "buona",
        "sant'" => "santa",
        other => other,
    }
}

/// One word as found in the text.
#[derive(Clone, PartialEq, Debug)]
pub struct Token {
    /// lower case, elision written out
    pub word: String,
    /// written with a capital letter
    pub capital: bool,
    /// first word of a sentence
    pub sentence_start: bool,
}

/// Split text into words. "L'acqua" → "l'", "acqua"; "dov'è" → "dove", "è".
/// Numbers and punctuation are skipped.
pub fn tokenize(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut sentence_start = true;
    let mut word = String::new();

    let mut push = |raw: &mut String, out: &mut Vec<Token>, sentence_start: &mut bool| {
        if raw.is_empty() {
            return;
        }
        let capital = raw.chars().next().map(char::is_uppercase).unwrap_or(false);
        let lower = raw.to_lowercase();
        let word = expand_elision(&lower).to_string();
        if word.chars().any(char::is_alphabetic) {
            out.push(Token { word, capital, sentence_start: *sentence_start });
            *sentence_start = false;
        }
        raw.clear();
    };

    for ch in text.chars() {
        if ch.is_alphabetic() {
            word.push(ch);
        } else if (ch == '\'' || ch == '’') && !word.is_empty() {
            // the apostrophe ends an elided word: keep it on that word
            word.push('\'');
            push(&mut word, &mut out, &mut sentence_start);
        } else {
            push(&mut word, &mut out, &mut sentence_start);
            if matches!(ch, '.' | '!' | '?' | '…' | '"' | '«' | '»' | '—' | ':') {
                sentence_start = true;
            } else if ch == '\n' {
                // a line break after a heading or a dialogue line starts a sentence
                sentence_start = true;
            }
        }
    }
    push(&mut word, &mut out, &mut sentence_start);
    out
}

/// Proper names: words written with a capital in the middle of a sentence and
/// never written in lower case anywhere in the text.
pub fn proper_names(tokens: &[Token]) -> HashSet<String> {
    let lower: HashSet<&str> = tokens.iter().filter(|t| !t.capital).map(|t| t.word.as_str()).collect();
    tokens
        .iter()
        .filter(|t| {
            t.capital
                // a known first name is a name even at the start of a sentence
                && (is_common_name(&t.word) || (!t.sentence_start && !lower.contains(t.word.as_str())))
        })
        .map(|t| t.word.clone())
        .collect()
}

/// The 20 most common Italian men's names. Stories name their characters
/// from these lists, and books never count them as words to learn.
pub const MALE_NAMES: [&str; 20] = [
    "Marco", "Luca", "Paolo", "Davide", "Matteo", "Andrea", "Francesco", "Alessandro", "Lorenzo", "Giuseppe",
    "Giovanni", "Roberto", "Stefano", "Antonio", "Simone", "Federico", "Riccardo", "Giorgio", "Pietro", "Fabio",
];

/// The 20 most common Italian women's names (see `MALE_NAMES`).
pub const FEMALE_NAMES: [&str; 20] = [
    "Giulia", "Sara", "Elena", "Laura", "Marta", "Francesca", "Anna", "Maria", "Sofia", "Alessia",
    "Martina", "Valentina", "Federica", "Silvia", "Paola", "Elisa", "Giorgia", "Alice", "Camilla", "Beatrice",
];

/// Is this (lower-case) word one of the 40 common first names?
pub fn is_common_name(word: &str) -> bool {
    MALE_NAMES.iter().chain(FEMALE_NAMES.iter()).any(|n| n.eq_ignore_ascii_case(word))
}

/// Word counts for a text, proper names left out.
pub fn word_counts(text: &str, names: &HashSet<String>) -> BTreeMap<String, u32> {
    let mut counts = BTreeMap::new();
    for t in tokenize(text) {
        if !names.contains(&t.word) {
            *counts.entry(t.word).or_insert(0) += 1;
        }
    }
    counts
}

/// A safe id piece: lower case ASCII letters and digits joined by '-'.
/// "Il faro di Positano" → "il-faro-di-positano"; "è" → "e".
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for ch in text.to_lowercase().chars() {
        let c = match ch {
            'à' | 'á' | 'â' => 'a',
            'è' | 'é' | 'ê' => 'e',
            'ì' | 'í' | 'î' => 'i',
            'ò' | 'ó' | 'ô' => 'o',
            'ù' | 'ú' | 'û' => 'u',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        };
        if c == '-' && (out.is_empty() || out.ends_with('-')) {
            continue;
        }
        out.push(c);
    }
    out.trim_end_matches('-').chars().take(40).collect()
}

// ─── Step 1: files (no database) ───────────────────────────────────────────

/// Why an import failed. Show `theme.t(err.message())`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImportError {
    /// not .txt or .md
    Unsupported,
    /// .epub (coming later)
    Epub,
    /// the file couldn't be read (or isn't UTF-8 text)
    Unreadable,
    /// no words in it
    Empty,
    /// the book folder couldn't be written
    Save,
    /// the database refused it
    Index,
}

impl ImportError {
    /// English, for `theme.t(...)`.
    pub fn message(self) -> &'static str {
        match self {
            ImportError::Unsupported => "Only .txt and .md books can be imported.",
            ImportError::Epub => "EPUB books aren't supported yet. Use .txt or .md for now.",
            ImportError::Unreadable => "Could not read the file.",
            ImportError::Empty => "The file has no text.",
            ImportError::Save => "Could not save the book.",
            ImportError::Index => "Could not add the book to the library.",
        }
    }
}

/// A book written to its folder, ready to be indexed.
#[derive(Clone, PartialEq, Debug)]
pub struct PreparedBook {
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    /// 'imported' or 'generated'
    pub origin: String,
    /// relative to the app folder: "media/books/<id>/"
    pub folder: String,
    /// (number, title, relative path of the chapter file, text)
    pub chapters: Vec<(u32, Option<String>, String, String)>,
}

/// Which import a file name gets: Some(true) for Markdown, Some(false) for text.
fn book_format(file_name: &str) -> std::result::Result<bool, ImportError> {
    let ext = file_name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" => Ok(true),
        "txt" | "text" => Ok(false),
        "epub" => Err(ImportError::Epub),
        _ => Err(ImportError::Unsupported),
    }
}

/// The title a file gets when none is given: "il_faro-di-positano.txt" → "il faro di positano".
pub fn title_from_file(file_name: &str) -> String {
    let name = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let stem = name.rsplit_once('.').map(|(s, _)| s).filter(|s| !s.is_empty()).unwrap_or(name);
    stem.replace(['_', '-'], " ").trim().to_string()
}

/// Save picked file bytes as a book folder: the original, one file per chapter,
/// and `book.json`. `id_hint` keeps ids unique (the time is fine). No database.
pub fn prepare_import(
    root: &Path,
    file_name: &str,
    bytes: &[u8],
    title: Option<&str>,
    author: Option<&str>,
    id_hint: &str,
) -> std::result::Result<PreparedBook, ImportError> {
    let markdown = book_format(file_name)?;
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::Unreadable)?;
    let text = text.trim_start_matches('\u{feff}');
    let ext = if markdown { "md" } else { "txt" };
    let title = title.map(str::to_string).unwrap_or_else(|| title_from_file(file_name));
    prepare_text(root, text, markdown, &title, author, "imported", id_hint, Some((bytes, ext)))
}

/// Write a book from text (e.g. a generated story). Same folder layout as an import.
#[allow(clippy::too_many_arguments)]
pub fn prepare_text(
    root: &Path,
    text: &str,
    markdown: bool,
    title: &str,
    author: Option<&str>,
    origin: &str,
    id_hint: &str,
    original: Option<(&[u8], &str)>,
) -> std::result::Result<PreparedBook, ImportError> {
    let parts = split_chapters(text, markdown);
    if parts.is_empty() {
        return Err(ImportError::Empty);
    }
    // never reuse a folder that's already there (a double tap, the same second)
    let base = format!("book-{}-{}", slug(title), slug(id_hint));
    let mut id = base.clone();
    let mut n = 2;
    while root.join(BOOKS_DIR).join(&id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    let folder = format!("{BOOKS_DIR}/{id}/");
    let dir = root.join(&folder);
    let write = |path: &Path, content: &str| fs::write(path, content).map_err(|_| ImportError::Save);

    fs::create_dir_all(dir.join("chapters")).map_err(|_| ImportError::Save)?;
    if let Some((bytes, ext)) = original {
        fs::write(dir.join(format!("original.{ext}")), bytes).map_err(|_| ImportError::Save)?;
    }

    let mut chapters = Vec::new();
    for (i, part) in parts.into_iter().enumerate() {
        let number = i as u32 + 1;
        let rel = format!("{folder}chapters/{number:02}.md");
        write(&root.join(&rel), &part.body)?;
        chapters.push((number, part.title, rel, part.body));
    }

    let manifest = serde_json::json!({
        "id": id,
        "title": title,
        "author": author,
        "origin": origin,
        "chapters": chapters.iter().map(|(n, t, rel, _)| serde_json::json!({
            "number": n,
            "title": t,
            "file": rel.trim_start_matches(&folder),
        })).collect::<Vec<_>>(),
    });
    let json = serde_json::to_string_pretty(&manifest).map_err(|_| ImportError::Save)?;
    write(&dir.join("book.json"), &json)?;

    Ok(PreparedBook {
        id,
        title: title.to_string(),
        author: author.map(str::to_string),
        origin: origin.to_string(),
        folder,
        chapters,
    })
}

// ─── Step 2: index (database) ──────────────────────────────────────────────

/// What indexing found.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct BookReport {
    pub book_id: String,
    pub chapters: u32,
    pub words: u32,
    /// words the app didn't know yet, added as locked terms
    pub new_terms: u32,
    pub readiness: f32,
    /// 'locked', 'stretch' or 'easy'
    pub band: String,
}

fn helper_words() -> &'static HashSet<String> {
    static WORDS: OnceLock<HashSet<String>> = OnceLock::new();
    WORDS.get_or_init(|| {
        settings()["rules"]["helpers"]["autoHelperWords"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    })
}

/// Find a word's term, or add it: a helper if it's in the helper list, else a
/// locked unclassified word with a progress row. Returns the term id.
fn term_for_word(tx: &Transaction, word: &str, at: &str, new_terms: &mut u32) -> Result<String> {
    // prefer a helper, then the most frequent match
    let found: Option<String> = tx
        .query_row(
            "SELECT id FROM terms WHERE normalized = ?1
             ORDER BY type = 'helper' DESC, COALESCE(frequency_rank, 999999) LIMIT 1",
            params![word],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        return Ok(id);
    }

    let helper = helper_words().contains(word);
    let prefix = if helper { "helper" } else { "word" };
    let base = format!("{prefix}-{}", slug(word));
    let mut id = base.clone();
    let mut n = 2;
    while tx
        .query_row("SELECT 1 FROM terms WHERE id = ?1", params![id], |_| Ok(()))
        .optional()?
        .is_some()
    {
        id = format!("{base}-{n}");
        n += 1;
    }
    tx.execute(
        "INSERT INTO terms (id, type, text, normalized, part_of_speech, level_source, created_at)
         VALUES (?1, ?2, ?3, ?3, 'unclassified', 'estimated', ?4)",
        params![id, if helper { "helper" } else { "word" }, word, at],
    )?;
    if !helper {
        tx.execute(
            "INSERT INTO term_progress (term_id, status, updated_at) VALUES (?1, 'locked', ?2)",
            params![id, at],
        )?;
    }
    *new_terms += 1;
    Ok(id)
}

/// Write one chapter's words into media_terms. Returns (term id → count).
fn index_chapter(
    tx: &Transaction,
    book_id: &str,
    chapter_id: &str,
    text: &str,
    names: &HashSet<String>,
    at: &str,
    new_terms: &mut u32,
) -> Result<HashMap<String, u32>> {
    let mut by_term: HashMap<String, u32> = HashMap::new();
    for (word, count) in word_counts(text, names) {
        let term = term_for_word(tx, &word, at, new_terms)?;
        *by_term.entry(term).or_insert(0) += count;
    }
    for (term, count) in &by_term {
        tx.execute(
            "INSERT INTO media_terms (media_type, media_id, term_id, occurrences) VALUES ('chapter', ?1, ?2, ?3)
             ON CONFLICT(media_type, media_id, term_id) DO UPDATE SET occurrences = excluded.occurrences",
            params![chapter_id, term, count],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO term_sources (term_id, source_type, source_id, added_at) VALUES (?1, 'book', ?2, ?3)",
            params![term, book_id, at],
        )?;
    }
    Ok(by_term)
}

/// The book's totals are the sum of its chapters.
fn rebuild_book_terms(tx: &Transaction, book_id: &str) -> Result<()> {
    tx.execute("DELETE FROM media_terms WHERE media_type = 'book' AND media_id = ?1", params![book_id])?;
    tx.execute(
        "INSERT INTO media_terms (media_type, media_id, term_id, occurrences)
         SELECT 'book', ?1, m.term_id, SUM(m.occurrences)
         FROM media_terms m JOIN chapters c ON c.id = m.media_id
         WHERE m.media_type = 'chapter' AND c.book_id = ?1
         GROUP BY m.term_id",
        params![book_id],
    )?;
    Ok(())
}

/// Add a prepared book to the index: book row, chapter rows, its words, readiness.
pub fn register_book(tx: &Transaction, book: &PreparedBook) -> Result<BookReport> {
    let at = now(tx)?;
    tx.execute(
        "INSERT INTO books (id, title, origin, author, folder, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![book.id, book.title, book.origin, book.author, book.folder, at],
    )?;

    // proper names are worked out over the whole book
    let all: String = book.chapters.iter().map(|c| c.3.as_str()).collect::<Vec<_>>().join("\n");
    let names = proper_names(&tokenize(&all));

    let mut new_terms = 0;
    let mut words = 0;
    for (number, title, rel, text) in &book.chapters {
        let chapter_id = format!("{}-ch{number:02}", book.id);
        let count = tokenize(text).iter().filter(|t| !names.contains(&t.word)).count() as u32;
        words += count;
        tx.execute(
            "INSERT INTO chapters (id, book_id, number, title, text_location, word_count, unlocked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![chapter_id, book.id, number, title, rel, count, at],
        )?;
        index_chapter(tx, &book.id, &chapter_id, text, &names, &at, &mut new_terms)?;
    }
    rebuild_book_terms(tx, &book.id)?;
    let (readiness, band) = refresh_readiness(tx, &book.id)?;

    Ok(BookReport {
        book_id: book.id.clone(),
        chapters: book.chapters.len() as u32,
        words,
        new_terms,
        readiness,
        band,
    })
}

/// Import picked file bytes in one go: write the files, then index them. If
/// indexing fails, the folder is removed again. Call `data.refresh_after_media()` after.
pub fn import_book(root: &Path, file_name: &str, bytes: &[u8]) -> std::result::Result<BookReport, ImportError> {
    let hint = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| format!("{:x}", d.as_secs()))
        .unwrap_or_else(|_| "0".into());
    let book = prepare_import(root, file_name, bytes, None, None, &hint)?;
    match crate::store::write(|tx| register_book(tx, &book)) {
        Some(report) => Ok(report),
        None => {
            let _ = fs::remove_dir_all(root.join(&book.folder));
            Err(ImportError::Index)
        }
    }
}

// ─── Readiness ─────────────────────────────────────────────────────────────

/// Minutes of practice a prep plan of `terms` words needs (assumeTermsPerMinute).
pub fn prep_minutes(terms: u32) -> u32 {
    let per_minute = settings()["rules"]["readiness"]["prepPlan"]["assumeTermsPerMinute"].as_f64().unwrap_or(0.6);
    (terms as f64 / per_minute.max(0.01)).ceil() as u32
}

/// 'locked' under lockedBelow, 'stretch' under easyFrom, else 'easy'.
pub fn band(readiness: f32) -> &'static str {
    let r = &settings()["rules"]["readiness"];
    let locked = r["lockedBelow"].as_f64().unwrap_or(0.85) as f32;
    let easy = r["easyFrom"].as_f64().unwrap_or(0.95) as f32;
    if readiness < locked {
        "locked"
    } else if readiness < easy {
        "stretch"
    } else {
        "easy"
    }
}

/// Recompute a book's readiness: occurrences of words that are familiar,
/// mastered or helpers ÷ all occurrences. A locked book gets a fresh prep plan.
pub fn refresh_readiness(tx: &Transaction, book_id: &str) -> Result<(f32, String)> {
    let (known, total): (f64, f64) = tx.query_row(
        "SELECT COALESCE(SUM(CASE WHEN t.type = 'helper' OR p.status IN ('familiar','mastered')
                                  THEN m.occurrences ELSE 0 END), 0),
                COALESCE(SUM(m.occurrences), 0)
         FROM media_terms m
         JOIN terms t ON t.id = m.term_id
         LEFT JOIN term_progress p ON p.term_id = m.term_id
         WHERE m.media_type = 'book' AND m.media_id = ?1",
        params![book_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let readiness = if total > 0.0 { (known / total) as f32 } else { 1.0 };
    let band = band(readiness).to_string();
    let at = now(tx)?;
    tx.execute(
        "UPDATE books SET readiness = ?1, readiness_band = ?2, readiness_updated_at = ?3 WHERE id = ?4",
        params![readiness as f64, band, at, book_id],
    )?;
    write_prep_plan(tx, book_id, band == "locked", known, total, &at)?;
    Ok((readiness, band))
}

/// Recompute every book that uses this term (call when a term turns familiar or mastered).
pub fn refresh_readiness_for_term(tx: &Transaction, term_id: &str) -> Result<()> {
    let books: Vec<String> = tx
        .prepare("SELECT media_id FROM media_terms WHERE media_type = 'book' AND term_id = ?1")?
        .query_map(params![term_id], |r| r.get(0))?
        .collect::<Result<_>>()?;
    for id in books {
        refresh_readiness(tx, &id)?;
    }
    Ok(())
}

/// Replace the book's open prep plan: the unknown words, most frequent first,
/// that lift readiness to targetReadiness. A ready book's open plan is closed.
fn write_prep_plan(tx: &Transaction, book_id: &str, locked: bool, known: f64, total: f64, at: &str) -> Result<()> {
    let plan_id = format!("prep-{book_id}");
    if !locked {
        tx.execute(
            "UPDATE prep_plans SET completed_at = ?1 WHERE id = ?2 AND completed_at IS NULL",
            params![at, plan_id],
        )?;
        return Ok(());
    }
    let r = &settings()["rules"]["readiness"]["prepPlan"];
    let target = r["targetReadiness"].as_f64().unwrap_or(0.85);
    let per_minute = r["assumeTermsPerMinute"].as_f64().unwrap_or(0.6);
    let minutes = settings()["preferences"]["dailyGoalMinutes"].as_f64().unwrap_or(10.0).max(1.0);

    let gaps: Vec<(String, i64)> = tx
        .prepare(
            "SELECT m.term_id, m.occurrences FROM media_terms m
             JOIN terms t ON t.id = m.term_id
             LEFT JOIN term_progress p ON p.term_id = m.term_id
             WHERE m.media_type = 'book' AND m.media_id = ?1
               AND t.type <> 'helper' AND COALESCE(p.status, 'locked') = 'locked'
             ORDER BY m.occurrences DESC, t.text",
        )?
        .query_map(params![book_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;

    let mut needed = Vec::new();
    let mut have = known;
    for (term, n) in gaps {
        if total > 0.0 && have / total >= target {
            break;
        }
        have += n as f64;
        needed.push(term);
    }
    let days = (needed.len() as f64 / (per_minute * minutes)).ceil() as i64;

    tx.execute("DELETE FROM prep_plan_terms WHERE plan_id = ?1", params![plan_id])?;
    tx.execute(
        "INSERT INTO prep_plans (id, book_id, created_at, target_readiness, minutes_per_day, estimated_ready_date)
         VALUES (?1, ?2, ?3, ?4, ?5, date('now', 'localtime', '+' || ?6 || ' days'))
         ON CONFLICT(id) DO UPDATE SET target_readiness = excluded.target_readiness,
             minutes_per_day = excluded.minutes_per_day,
             estimated_ready_date = excluded.estimated_ready_date, completed_at = NULL",
        params![plan_id, book_id, at, target, minutes as i64, days],
    )?;
    for (i, term) in needed.iter().enumerate() {
        tx.execute(
            "INSERT INTO prep_plan_terms (plan_id, term_id, priority) VALUES (?1, ?2, ?3)",
            params![plan_id, term, i as i64 + 1],
        )?;
    }
    Ok(())
}

// ─── Delete and launch check ───────────────────────────────────────────────

fn delete_chapter_rows(tx: &Transaction, chapter_id: &str) -> Result<()> {
    tx.execute("DELETE FROM media_terms WHERE media_type = 'chapter' AND media_id = ?1", params![chapter_id])?;
    tx.execute("DELETE FROM chapter_unlock_terms WHERE chapter_id = ?1", params![chapter_id])?;
    tx.execute("DELETE FROM chapters WHERE id = ?1", params![chapter_id])?;
    Ok(())
}

/// Remove a book from the index. Words it added stay (with any progress made on them).
fn delete_book_rows(tx: &Transaction, book_id: &str) -> Result<()> {
    let chapters: Vec<String> = tx
        .prepare("SELECT id FROM chapters WHERE book_id = ?1")?
        .query_map(params![book_id], |r| r.get(0))?
        .collect::<Result<_>>()?;
    for c in chapters {
        delete_chapter_rows(tx, &c)?;
    }
    tx.execute("DELETE FROM media_terms WHERE media_type = 'book' AND media_id = ?1", params![book_id])?;
    tx.execute(
        "DELETE FROM prep_plan_terms WHERE plan_id IN (SELECT id FROM prep_plans WHERE book_id = ?1)",
        params![book_id],
    )?;
    tx.execute("DELETE FROM prep_plans WHERE book_id = ?1", params![book_id])?;
    tx.execute("DELETE FROM term_sources WHERE source_type = 'book' AND source_id = ?1", params![book_id])?;
    tx.execute("UPDATE books SET remix_of_book_id = NULL WHERE remix_of_book_id = ?1", params![book_id])?;
    tx.execute("DELETE FROM books WHERE id = ?1", params![book_id])?;
    Ok(())
}

/// Delete a book: its index rows, then its folder.
pub fn delete_book(tx: &Transaction, root: &Path, book_id: &str) -> Result<()> {
    let folder: Option<String> = tx
        .query_row("SELECT folder FROM books WHERE id = ?1", params![book_id], |r| r.get(0))
        .optional()?;
    delete_book_rows(tx, book_id)?;
    if let Some(folder) = folder {
        let dir = root.join(folder);
        // only ever delete inside media/books
        if dir.starts_with(root.join(BOOKS_DIR)) {
            let _ = fs::remove_dir_all(dir);
        }
    }
    Ok(())
}

/// What the launch check changed.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ReconcileReport {
    /// books whose folder is gone
    pub removed_books: Vec<String>,
    /// chapters whose file is gone (their book stays)
    pub removed_chapters: u32,
    /// folders with a book.json that weren't in the index yet
    pub adopted_books: Vec<String>,
    /// imported video files that are gone
    pub removed_videos: u32,
}

impl ReconcileReport {
    pub fn changed(&self) -> bool {
        !self.removed_books.is_empty() || self.removed_chapters > 0 || !self.adopted_books.is_empty() || self.removed_videos > 0
    }
}

/// The launch check. Quick: it only looks at whether files exist, and reads
/// text only for a folder it adopts.
pub fn reconcile(tx: &Transaction, root: &Path) -> Result<ReconcileReport> {
    let mut report = ReconcileReport::default();

    // 1. index rows whose files are gone
    let books: Vec<(String, String)> = tx
        .prepare("SELECT id, folder FROM books")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    let mut known_folders = HashSet::new();
    for (id, folder) in books {
        known_folders.insert(folder.trim_end_matches('/').to_string());
        if !root.join(&folder).is_dir() {
            delete_book_rows(tx, &id)?;
            report.removed_books.push(id);
            continue;
        }
        let chapters: Vec<(String, String)> = tx
            .prepare("SELECT id, text_location FROM chapters WHERE book_id = ?1")?
            .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        let mut missing = 0;
        for (chapter_id, rel) in &chapters {
            if !root.join(rel).is_file() {
                delete_chapter_rows(tx, chapter_id)?;
                missing += 1;
            }
        }
        if missing == 0 {
            continue;
        }
        if missing == chapters.len() {
            delete_book_rows(tx, &id)?;
            report.removed_books.push(id);
        } else {
            report.removed_chapters += missing as u32;
            rebuild_book_terms(tx, &id)?;
            refresh_readiness(tx, &id)?;
        }
    }

    // 2. folders with a book.json but no index row
    if let Ok(entries) = fs::read_dir(root.join(BOOKS_DIR)) {
        for entry in entries.flatten() {
            let dir = entry.path();
            let rel = format!("{BOOKS_DIR}/{}", entry.file_name().to_string_lossy());
            if !dir.is_dir() || known_folders.contains(&rel) {
                continue;
            }
            if let Some(book) = read_manifest(root, &dir, &rel) {
                // a folder whose id is already used elsewhere is skipped
                let taken = tx
                    .query_row("SELECT 1 FROM books WHERE id = ?1", params![book.id], |_| Ok(()))
                    .optional()?
                    .is_some();
                if !taken && !book.chapters.is_empty() {
                    register_book(tx, &book)?;
                    report.adopted_books.push(book.id);
                }
            }
        }
    }

    // 3. imported video files that are gone (links have no file)
    let videos: Vec<(String, String)> = tx
        .prepare("SELECT id, location FROM videos WHERE origin <> 'link'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    for (id, location) in videos {
        let path = PathBuf::from(&location);
        let path = if path.is_absolute() { path } else { root.join(path) };
        if !path.is_file() {
            delete_video(tx, &id)?;
            report.removed_videos += 1;
        }
    }
    Ok(report)
}

/// Read `book.json` and the chapter files it lists that still exist.
fn read_manifest(root: &Path, dir: &Path, rel: &str) -> Option<PreparedBook> {
    let json: Value = serde_json::from_str(&fs::read_to_string(dir.join("book.json")).ok()?).ok()?;
    let id = json["id"].as_str()?.to_string();
    let folder = format!("{rel}/");
    let mut chapters = Vec::new();
    for c in json["chapters"].as_array()? {
        let (Some(number), Some(file)) = (c["number"].as_u64(), c["file"].as_str()) else { continue };
        let path = format!("{folder}{file}");
        if let Ok(text) = fs::read_to_string(root.join(&path)) {
            chapters.push((number as u32, c["title"].as_str().map(str::to_string), path, text));
        }
    }
    Some(PreparedBook {
        id,
        title: json["title"].as_str().unwrap_or("Libro").to_string(),
        author: json["author"].as_str().map(str::to_string),
        origin: json["origin"].as_str().filter(|o| ["generated", "imported", "remix"].contains(o)).unwrap_or("imported").to_string(),
        folder,
        chapters,
    })
}

/// A chapter's text, for the reader.
pub fn chapter_text(conn: &Connection, root: &Path, chapter_id: &str) -> Option<String> {
    let rel: String = conn
        .query_row("SELECT text_location FROM chapters WHERE id = ?1", params![chapter_id], |r| r.get(0))
        .ok()?;
    fs::read_to_string(root.join(rel)).ok()
}

// ─── Reading ───────────────────────────────────────────────────────────────

/// One chapter in a book's contents.
#[derive(Clone, PartialEq, Debug)]
pub struct ChapterInfo {
    pub id: String,
    pub number: u32,
    pub title: Option<String>,
    pub done: bool,
}

pub fn chapters(conn: &Connection, book_id: &str) -> Result<Vec<ChapterInfo>> {
    conn.prepare("SELECT id, number, title, completed_at IS NOT NULL FROM chapters WHERE book_id = ?1 ORDER BY number")?
        .query_map(params![book_id], |r| {
            Ok(ChapterInfo { id: r.get(0)?, number: r.get::<_, i64>(1)? as u32, title: r.get(2)?, done: r.get(3)? })
        })?
        .collect()
}

/// Opening a book: remember when, and return the chapter to start on (1 for a new book).
pub fn open_book(tx: &Transaction, book_id: &str) -> Result<u32> {
    let at = now(tx)?;
    tx.execute("UPDATE books SET last_opened_at = ?1 WHERE id = ?2", params![at, book_id])?;
    let position: f64 = tx
        .query_row("SELECT position FROM books WHERE id = ?1", params![book_id], |r| r.get(0))
        .optional()?
        .unwrap_or(0.0);
    Ok((position as u32).max(1))
}

/// Moving to another chapter: `books.position` keeps the chapter number.
pub fn set_chapter(tx: &Transaction, book_id: &str, number: u32) -> Result<()> {
    tx.execute("UPDATE books SET position = ?1 WHERE id = ?2", params![number, book_id])?;
    Ok(())
}

/// Finishing a chapter (reading to its end). The last one finishes the book.
pub fn finish_chapter(tx: &Transaction, chapter_id: &str) -> Result<()> {
    let at = now(tx)?;
    tx.execute(
        "UPDATE chapters SET completed_at = COALESCE(completed_at, ?1) WHERE id = ?2",
        params![at, chapter_id],
    )?;
    tx.execute(
        "UPDATE books SET finished_at = COALESCE(finished_at, ?1)
         WHERE id = (SELECT book_id FROM chapters WHERE id = ?2)
           AND NOT EXISTS (SELECT 1 FROM chapters c
                           WHERE c.book_id = (SELECT book_id FROM chapters WHERE id = ?2)
                             AND c.completed_at IS NULL)",
        params![at, chapter_id],
    )?;
    Ok(())
}

// ─── Video links ───────────────────────────────────────────────────────────

/// The YouTube video id in a link, if it is one: watch?v=, youtu.be/, /shorts/, /embed/, /live/.
pub fn youtube_id(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.trim_start_matches("www.").trim_start_matches("m.").trim_start_matches("music.");
    let id = match host {
        "youtu.be" => path.split(['?', '&', '#', '/']).next()?,
        "youtube.com" | "youtube-nocookie.com" => {
            if let Some(q) = path.strip_prefix("watch") {
                q.split(['?', '&']).find_map(|p| p.strip_prefix("v="))?.split('#').next()?
            } else {
                let mut parts = path.split('/');
                match parts.next()? {
                    "shorts" | "embed" | "live" | "v" => parts.next()?.split(['?', '&', '#']).next()?,
                    _ => return None,
                }
            }
        }
        _ => return None,
    };
    let ok = id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then(|| id.to_string())
}

/// Save a pasted video link. YouTube links are stored in one standard form;
/// other https links are kept as typed. Returns the video id, or None if the
/// text isn't a link. The title can be edited later; it defaults to the site.
pub fn add_video_link(tx: &Transaction, url: &str, title: Option<&str>) -> Result<Option<String>> {
    let url = url.trim();
    let (location, site, id) = if let Some(yt) = youtube_id(url) {
        (format!("https://www.youtube.com/watch?v={yt}"), "youtube.com".to_string(), format!("yt-{yt}"))
    } else if let Some(rest) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("").trim_start_matches("www.").to_string();
        if !host.contains('.') {
            return Ok(None);
        }
        let n: i64 = tx.query_row("SELECT COUNT(*) FROM videos", [], |r| r.get(0))?;
        (url.to_string(), host.clone(), format!("link-{}-{}", slug(&host), n + 1))
    } else {
        return Ok(None);
    };

    let at = now(tx)?;
    let title = title.map(str::to_string).unwrap_or_else(|| site.clone());
    tx.execute(
        "INSERT INTO videos (id, title, origin, location, site, created_at) VALUES (?1, ?2, 'link', ?3, ?4, ?5)
         ON CONFLICT(id) DO NOTHING",
        params![id, title, location, site, at],
    )?;
    Ok(Some(id))
}

/// Opening a video: it moves to the front of the list.
pub fn touch_video(tx: &Transaction, video_id: &str) -> Result<()> {
    let at = now(tx)?;
    tx.execute("UPDATE videos SET last_watched_at = ?1 WHERE id = ?2", params![at, video_id])?;
    Ok(())
}

pub fn rename_video(tx: &Transaction, video_id: &str, title: &str) -> Result<()> {
    tx.execute("UPDATE videos SET title = ?1 WHERE id = ?2", params![title.trim(), video_id])?;
    Ok(())
}

/// Remember where playback stopped; `finished` marks it watched.
pub fn save_video_position(tx: &Transaction, video_id: &str, position_sec: f64, finished: bool) -> Result<()> {
    let at = now(tx)?;
    tx.execute(
        "UPDATE videos SET position_sec = ?1, last_watched_at = ?2,
                finished_at = CASE WHEN ?3 = 1 THEN COALESCE(finished_at, ?2) ELSE finished_at END
         WHERE id = ?4",
        params![position_sec, at, finished as i64, video_id],
    )?;
    Ok(())
}

pub fn delete_video(tx: &Transaction, video_id: &str) -> Result<()> {
    tx.execute("DELETE FROM media_terms WHERE media_type = 'video' AND media_id = ?1", params![video_id])?;
    tx.execute("DELETE FROM videos WHERE id = ?1", params![video_id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        tokenize(text).into_iter().map(|t| t.word).collect()
    }

    #[test]
    fn common_names_are_names_even_first_in_a_sentence() {
        let names = proper_names(&tokenize("Anna è a casa. Marco dorme. Il cane mangia."));
        assert!(names.contains("anna") && names.contains("marco"));
        assert!(!names.contains("il"));
        // lower case is an ordinary word
        assert!(proper_names(&tokenize("Il valore massimo è alto.")).is_empty());
        assert_eq!(MALE_NAMES.len() + FEMALE_NAMES.len(), 40);
    }

    #[test]
    fn elision_splits_and_expands() {
        assert_eq!(words("L'acqua è fredda."), ["l'", "acqua", "è", "fredda"]);
        assert_eq!(words("Dov’è il bagno?"), ["dove", "è", "il", "bagno"]);
        assert_eq!(words("C'è un'amica."), ["ci", "è", "un'", "amica"]);
        assert_eq!(words("Ha 3 gatti, 20 cani!"), ["ha", "gatti", "cani"]);
    }

    #[test]
    fn names_are_left_out() {
        let tokens = tokenize("Marco va a Roma. Poi Marco mangia. Il mare è bello. Mare!");
        let names = proper_names(&tokens);
        assert!(names.contains("roma"));
        assert!(names.contains("marco"));
        assert!(!names.contains("mare")); // also written in lower case
        assert!(!names.contains("poi"));  // only at the start of a sentence
    }

    #[test]
    fn markdown_splits_at_headings() {
        let text = "# Capitolo uno\nC'era una volta.\n\n## Capitolo due\nPoi arrivò il mare.\n";
        let ch = split_chapters(text, true);
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].title.as_deref(), Some("Capitolo uno"));
        assert_eq!(ch[1].body, "Poi arrivò il mare.");
    }

    #[test]
    fn plain_text_splits_at_capitolo_lines() {
        let text = "Il faro\n\nCapitolo 1\nLa notte era buia.\nCapitolo 2\nIl giorno dopo.";
        let ch = split_chapters(text, false);
        assert_eq!(ch.len(), 2); // "Il faro" is too short to keep
        assert_eq!(ch[1].title.as_deref(), Some("Capitolo 2"));
    }

    #[test]
    fn text_without_headings_is_chunked() {
        let para = "parola ".repeat(400);
        let text = vec![para.as_str(); 6].join("\n\n"); // 2,400 words
        let ch = split_chapters(&text, false);
        assert_eq!(ch.len(), 2);
        assert!(ch.iter().all(|c| c.title.is_none()));
    }

    #[test]
    fn slugs_are_safe() {
        assert_eq!(slug("Il faro di Positano!"), "il-faro-di-positano");
        assert_eq!(slug("è"), "e");
        assert_eq!(slug("  ../etc  "), "etc");
    }

    #[test]
    fn titles_from_file_names() {
        assert_eq!(title_from_file("Il_faro-di-Positano.txt"), "Il faro di Positano");
        assert_eq!(title_from_file("/storage/emulated/0/Download/storia.md"), "storia");
    }

    #[test]
    fn bands_follow_the_rules() {
        assert_eq!(band(0.5), "locked");
        assert_eq!(band(0.90), "stretch");
        assert_eq!(band(0.97), "easy");
    }

    #[test]
    fn youtube_links() {
        let id = Some("dQw4w9WgXcQ".to_string());
        assert_eq!(youtube_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42"), id);
        assert_eq!(youtube_id("https://youtu.be/dQw4w9WgXcQ?si=abc"), id);
        assert_eq!(youtube_id("youtube.com/shorts/dQw4w9WgXcQ"), id);
        assert_eq!(youtube_id("https://m.youtube.com/watch?feature=share&v=dQw4w9WgXcQ"), id);
        assert_eq!(youtube_id("https://vimeo.com/123"), None);
        assert_eq!(youtube_id("https://youtube.com/watch?v=short"), None);
    }
}
