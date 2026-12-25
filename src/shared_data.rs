//! shared_data.rs — reads used by more than one screen.
//! Screen-only reads live next to their screen in `screens/<screen>/data.rs`.
//!
//! Call through the store:  `store::read(shared_data::player)`

use rusqlite::{params, Connection, OptionalExtension, Result};

use crate::state::Language;


// ---------- terms (Vault, Practice, Chat) ----------

/// learned state of a term. Only moves forward.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Locked,
    Familiar,
    Mastered,
}

impl Status {
    pub(crate) fn from_db(s: &str) -> Self {
        match s {
            "mastered" => Status::Mastered,
            "familiar" => Status::Familiar,
            _ => Status::Locked,
        }
    }
}

/// One term as a row in a list.
#[derive(Clone, PartialEq, Debug)]
pub struct TermSummary {
    pub id: String,
    /// 'word', 'phrase', 'idiom' or 'helper'
    pub kind: String,
    pub text: String,
    pub part_of_speech: String,
    pub level: Option<String>,
    /// None for helpers (they have no progress: always known)
    pub status: Option<Status>,
    /// understanding points toward mastery (10 = mastered)
    pub points: f32,
}

/// Everything the term page shows.
#[derive(Clone, PartialEq, Debug)]
pub struct TermDetail {
    pub term: TermSummary,
    pub gender: Option<String>,
    pub article: Option<String>,
    /// the root's text for a form ('andare' for 'vado')
    pub root: Option<String>,
    /// green spoken sentences containing this term
    pub speaking_greens: u32,
    /// different practice activities that gave a hit
    pub distinct_contexts: u32,
    /// words inside a phrase or idiom, in order
    pub components: Vec<TermSummary>,
    /// simple Italian example sentences
    pub examples: Vec<String>,
    pub tags: Vec<String>,
}

pub(crate) const TERM_COLUMNS: &str = "t.id, t.type, t.text, t.part_of_speech, t.level, p.status, COALESCE(p.understanding_points, 0)";

pub(crate) fn term_row(r: &rusqlite::Row) -> Result<TermSummary> {
    let status: Option<String> = r.get(5)?;
    Ok(TermSummary {
        id: r.get(0)?,
        kind: r.get(1)?,
        text: r.get(2)?,
        part_of_speech: r.get(3)?,
        level: r.get(4)?,
        status: status.as_deref().map(Status::from_db),
        points: r.get::<_, f64>(6)? as f32,
    })
}

/// One term with its progress, examples, parts and tags.
pub fn term_detail(conn: &Connection, term_id: &str) -> Result<Option<TermDetail>> {
    let sql = format!(
        "SELECT {TERM_COLUMNS}, t.gender, t.article, r.text, COALESCE(p.speaking_greens, 0), COALESCE(p.distinct_contexts, 0)
         FROM terms t
         LEFT JOIN term_progress p ON p.term_id = t.id
         LEFT JOIN terms r ON r.id = t.root_term_id
         WHERE t.id = ?1"
    );
    let head = conn
        .query_row(&sql, params![term_id], |r| {
            Ok((
                term_row(r)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, i64>(10)? as u32,
                r.get::<_, i64>(11)? as u32,
            ))
        })
        .optional()?;
    let Some((term, gender, article, root, speaking_greens, distinct_contexts)) = head else {
        return Ok(None);
    };

    let sql = format!(
        "SELECT {TERM_COLUMNS} FROM term_components c
         JOIN terms t ON t.id = c.word_term_id
         LEFT JOIN term_progress p ON p.term_id = t.id
         WHERE c.phrase_term_id = ?1 ORDER BY c.position"
    );
    let components = conn
        .prepare(&sql)?
        .query_map(params![term_id], term_row)?
        .collect::<Result<Vec<_>>>()?;

    let examples = conn
        .prepare("SELECT sentence_it FROM term_examples WHERE term_id = ?1 ORDER BY id")?
        .query_map(params![term_id], |r| r.get(0))?
        .collect::<Result<Vec<String>>>()?;

    let tags = conn
        .prepare("SELECT tag FROM term_tags WHERE term_id = ?1 ORDER BY tag")?
        .query_map(params![term_id], |r| r.get(0))?
        .collect::<Result<Vec<String>>>()?;

    Ok(Some(TermDetail {
        term,
        gender,
        article,
        root,
        speaking_greens,
        distinct_contexts,
        components,
        examples,
        tags,
    }))
}

// ---------- totals (Vault, Home) ----------

/// How many terms are at each status, plus the unique word counter.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Counts {
    pub locked: u32,
    pub familiar: u32,
    pub mastered: u32,
    /// unique words (not phrases, not helpers) you know: familiar or mastered
    pub words_known: u32,
    pub helpers: u32,
}

pub fn counts(conn: &Connection) -> Result<Counts> {
    let mut c = Counts::default();
    let mut stmt = conn.prepare("SELECT status, SUM(n) FROM v_counts_by_status GROUP BY status")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    for row in rows {
        let (status, n) = row?;
        match status.as_str() {
            "mastered" => c.mastered = n as u32,
            "familiar" => c.familiar = n as u32,
            _ => c.locked = n as u32,
        }
    }
    c.words_known = conn.query_row(
        "SELECT COUNT(DISTINCT t.normalized) FROM terms t JOIN term_progress p ON p.term_id = t.id
         WHERE t.type = 'word' AND p.status IN ('familiar','mastered')",
        [],
        |r| r.get::<_, i64>(0),
    )? as u32;
    c.helpers = conn.query_row("SELECT COUNT(*) FROM v_helpers", [], |r| r.get::<_, i64>(0))? as u32;
    Ok(c)
}

// ---------- player (Home, Market, header coins) ----------

/// The player level card.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Player {
    pub level: u32,
    /// XP inside the current level
    pub xp: f32,
    pub xp_total: f32,
    pub coins: u32,
}

pub fn player(conn: &Connection) -> Result<Player> {
    conn.query_row("SELECT level, xp, xp_total, coins FROM player WHERE id = 1", [], |r| {
        Ok(Player {
            level: r.get::<_, i64>(0)? as u32,
            xp: r.get::<_, f64>(1)? as f32,
            xp_total: r.get::<_, f64>(2)? as f32,
            coins: r.get::<_, i64>(3)? as u32,
        })
    })
}

/// One of Voice / Reading / Ear.
#[derive(Clone, PartialEq, Debug)]
pub struct Stat {
    /// 'voice', 'reading' or 'ear'
    pub stat: String,
    pub level: u32,
    pub points: f32,
    pub total: f32,
}

pub fn stats(conn: &Connection) -> Result<Vec<Stat>> {
    conn.prepare(
        "SELECT stat, level, points, total FROM stats
         ORDER BY CASE stat WHEN 'voice' THEN 0 WHEN 'reading' THEN 1 ELSE 2 END",
    )?
    .query_map([], |r| {
        Ok(Stat {
            stat: r.get(0)?,
            level: r.get::<_, i64>(1)? as u32,
            points: r.get::<_, f64>(2)? as f32,
            total: r.get::<_, f64>(3)? as f32,
        })
    })?
    .collect()
}

// ---------- interface text from data/strings/{en,it}.json ----------

/// Look up a line of interface text, e.g. `ui_text(lang, "canDo.coffee")`.
/// Same as `i18n::tr`; kept so data code doesn't need the theme.
pub fn ui_text(lang: Language, key: &str) -> String {
    crate::i18n::tr(lang, key).to_string()
}
