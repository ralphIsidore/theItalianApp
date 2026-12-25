//! queries.rs — the reads screens use to fill the ui components.
//!
//! Each function takes a connection and returns plain data. Call them through
//! the store so the connection is handled for you:
//!
//!     let shelves = store::read(queries::vault_shelves).unwrap_or_default();
//!     let term = store::read(|c| queries::term_detail(c, "noun-caffe")).flatten();
//!
//! Nothing here writes. Nothing here knows about the screen it's used on.

use rusqlite::{params, Connection, OptionalExtension, Result};
use std::collections::BTreeMap;

use crate::state::Language;

const SETTINGS: &str = include_str!("../data/settings.json");
const STRINGS_EN: &str = include_str!("../data/strings/en.json");
const STRINGS_IT: &str = include_str!("../data/strings/it.json");

// =====================================================================
// Terms
// =====================================================================

/// learned state of a term. Only moves forward.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Locked,
    Familiar,
    Mastered,
}

impl Status {
    fn from_db(s: &str) -> Self {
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

const TERM_COLUMNS: &str = "t.id, t.type, t.text, t.part_of_speech, t.level, p.status, COALESCE(p.understanding_points, 0)";

fn term_row(r: &rusqlite::Row) -> Result<TermSummary> {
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

/// Italian search in the Vault: matches the start of any word in the term.
/// Helpers are left out. Mastered first, then familiar, then the rest.
pub fn search_terms(conn: &Connection, query: &str, limit: u32) -> Result<Vec<TermSummary>> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT {TERM_COLUMNS} FROM terms t
         LEFT JOIN term_progress p ON p.term_id = t.id
         WHERE t.type <> 'helper'
           AND (t.normalized LIKE ?1 || '%' OR t.normalized LIKE '% ' || ?1 || '%' OR lower(t.text) LIKE ?1 || '%')
         ORDER BY CASE p.status WHEN 'mastered' THEN 0 WHEN 'familiar' THEN 1 ELSE 2 END,
                  COALESCE(t.frequency_rank, 999999), t.text
         LIMIT ?2"
    );
    conn.prepare(&sql)?
        .query_map(params![q, limit], term_row)?
        .collect()
}

/// The tiny everyday words (il, di, a ...), always known, never practised.
pub fn helpers(conn: &Connection) -> Result<Vec<TermSummary>> {
    let sql = format!(
        "SELECT {TERM_COLUMNS} FROM terms t LEFT JOIN term_progress p ON p.term_id = t.id
         WHERE t.type = 'helper' ORDER BY t.text"
    );
    conn.prepare(&sql)?.query_map([], term_row)?.collect()
}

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

// =====================================================================
// Vault shelves
// =====================================================================

/// One theme on the Vault's shelf grid, showing the tier you're working on.
/// Fits a `Tile`: title = name, meta = "Tier {tier} · {mastered} of {total}",
/// progress = mastered / total, Complete when every tier is gold.
#[derive(Clone, PartialEq, Debug)]
pub struct Shelf {
    pub theme_id: String,
    /// the tier being shown (the first open one that isn't gold yet)
    pub shelf_id: String,
    pub name: String,
    /// 'theme', 'frequency', 'source' or 'custom'
    pub kind: String,
    pub tier: u32,
    pub tiers: u32,
    pub total: u32,
    pub mastered: u32,
    pub familiar: u32,
    /// every tier of this theme is gold
    pub complete: bool,
    /// no tier of this theme is open yet
    pub locked: bool,
}

impl Shelf {
    pub fn progress(&self) -> f32 {
        if self.total == 0 { 0.0 } else { self.mastered as f32 / self.total as f32 }
    }
}

/// Every theme, in shelf order, at its current tier.
pub fn vault_shelves(conn: &Connection) -> Result<Vec<Shelf>> {
    struct TierRow {
        shelf_id: String,
        theme_id: String,
        name: String,
        kind: String,
        sort: i64,
        tier: u32,
        unlocked: bool,
        completed: bool,
        total: u32,
        mastered: u32,
        familiar: u32,
    }
    let mut stmt = conn.prepare(
        "SELECT id, theme_id, name, kind, sort_order, tier, unlocked_at IS NOT NULL, completed_at IS NOT NULL,
                total, mastered, familiar
         FROM v_shelf_progress ORDER BY sort_order, theme_id, tier",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TierRow {
            shelf_id: r.get(0)?,
            theme_id: r.get(1)?,
            name: r.get(2)?,
            kind: r.get(3)?,
            sort: r.get(4)?,
            tier: r.get::<_, i64>(5)? as u32,
            unlocked: r.get(6)?,
            completed: r.get(7)?,
            total: r.get::<_, i64>(8)? as u32,
            mastered: r.get::<_, i64>(9)? as u32,
            familiar: r.get::<_, i64>(10)? as u32,
        })
    })?;

    // group tiers by theme, keeping shelf order
    let mut themes: BTreeMap<(i64, String), Vec<TierRow>> = BTreeMap::new();
    for row in rows {
        let row = row?;
        themes.entry((row.sort, row.theme_id.clone())).or_default().push(row);
    }

    let mut shelves = Vec::new();
    for (_, tiers) in themes {
        let count = tiers.len() as u32;
        let complete = tiers.iter().all(|t| t.completed);
        let locked = !tiers.iter().any(|t| t.unlocked);
        // show the first open tier that isn't gold; else the last tier
        let shown = tiers
            .iter()
            .find(|t| t.unlocked && !t.completed)
            .or_else(|| tiers.last())
            .expect("a theme has at least one tier");
        shelves.push(Shelf {
            theme_id: shown.theme_id.clone(),
            shelf_id: shown.shelf_id.clone(),
            name: shown.name.clone(),
            kind: shown.kind.clone(),
            tier: shown.tier,
            tiers: count,
            total: shown.total,
            mastered: shown.mastered,
            familiar: shown.familiar,
            complete,
            locked,
        });
    }
    Ok(shelves)
}

/// The terms on one shelf tier.
pub fn shelf_terms(conn: &Connection, shelf_id: &str) -> Result<Vec<TermSummary>> {
    let sql = format!(
        "SELECT {TERM_COLUMNS} FROM shelf_terms s
         JOIN terms t ON t.id = s.term_id
         LEFT JOIN term_progress p ON p.term_id = t.id
         WHERE s.shelf_id = ?1
         ORDER BY CASE p.status WHEN 'mastered' THEN 0 WHEN 'familiar' THEN 1 ELSE 2 END,
                  COALESCE(t.frequency_rank, 999999), t.text"
    );
    conn.prepare(&sql)?.query_map(params![shelf_id], term_row)?.collect()
}

// =====================================================================
// Home
// =====================================================================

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

/// The finish line on Home: 80% of the 2,000 most common spoken words.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Graduation {
    /// everyday words you know (familiar or mastered)
    pub known: u32,
    /// how many you need (1,600 by default)
    pub target: u32,
    /// size of the everyday list (2,000)
    pub list_size: u32,
}

impl Graduation {
    /// 0.0 to 1.0 toward the target.
    pub fn progress(&self) -> f32 {
        if self.target == 0 { 0.0 } else { (self.known as f32 / self.target as f32).min(1.0) }
    }
}

pub fn graduation(conn: &Connection) -> Result<Graduation> {
    let settings: serde_json::Value = serde_json::from_str(SETTINGS).unwrap_or_default();
    let rule = &settings["rules"]["graduation"];
    let list_size = rule["listSize"].as_u64().unwrap_or(2000) as u32;
    let share = rule["target"].as_f64().unwrap_or(0.8);
    let known = conn.query_row(
        "SELECT COUNT(*) FROM term_tags g JOIN term_progress p ON p.term_id = g.term_id
         WHERE g.tag = 'everyday' AND p.status IN ('familiar','mastered')",
        [],
        |r| r.get::<_, i64>(0),
    )? as u32;
    Ok(Graduation { known, target: (list_size as f64 * share).round() as u32, list_size })
}

/// One "You can now" line.
#[derive(Clone, PartialEq, Debug)]
pub struct CanDo {
    pub id: String,
    /// the line in the chosen language
    pub label: String,
    /// unlocked but not shown on Home yet: draw a NEW badge
    pub is_new: bool,
}

/// Unlocked "You can now" lines, newest first.
pub fn can_do(conn: &Connection, lang: Language) -> Result<Vec<CanDo>> {
    conn.prepare(
        "SELECT id, label_key, seen_at IS NULL FROM can_do
         WHERE unlocked_at IS NOT NULL ORDER BY unlocked_at DESC",
    )?
    .query_map([], |r| {
        let key: String = r.get(1)?;
        Ok(CanDo { id: r.get(0)?, label: ui_text(lang, &key), is_new: r.get(2)? })
    })?
    .collect()
}

/// Today's phrase, once the day logic has picked one.
pub fn phrase_of_day(conn: &Connection) -> Result<Option<TermSummary>> {
    let sql = format!(
        "SELECT {TERM_COLUMNS} FROM app_days d
         JOIN terms t ON t.id = d.phrase_of_day_term_id
         LEFT JOIN term_progress p ON p.term_id = t.id
         WHERE d.date = (SELECT COALESCE(current_day, date('now','localtime')) FROM clock_guard WHERE id = 1)"
    );
    conn.query_row(&sql, [], term_row).optional()
}

// =====================================================================
// Calendar: the days you showed up
// =====================================================================

/// One day on the calendar.
#[derive(Clone, PartialEq, Debug)]
pub struct Day {
    pub date: String,
    pub practised: bool,
    pub drop: bool,
    pub is_today: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct PracticeDays {
    /// oldest first, today last, one entry per calendar day (gaps filled in)
    pub days: Vec<Day>,
    /// 0 = Monday ... 6 = Sunday
    pub today_weekday: u8,
}

impl PracticeDays {
    /// Ready for the `Calendar` component: `Calendar { days: d.marks(), today_weekday: d.today_weekday }`
    pub fn marks(&self) -> Vec<crate::components::DayMark> {
        use crate::components::DayMark;
        self.days
            .iter()
            .map(|d| match (d.practised, d.drop, d.is_today) {
                (true, true, _) => DayMark::Drop,
                (true, false, _) => DayMark::Practised,
                (false, _, true) => DayMark::Today,
                (false, _, false) => DayMark::None,
            })
            .collect()
    }
}

/// The last `weeks` weeks of days. Days the app wasn't opened count as not practised.
/// Today is the app's own day (clock_guard), so changing the phone's clock doesn't move it.
pub fn practice_days(conn: &Connection, weeks: u32) -> Result<PracticeDays> {
    let span = (weeks.max(1) * 7) as i64 - 1;
    let today: String = conn.query_row(
        "SELECT COALESCE((SELECT current_day FROM clock_guard WHERE id = 1), date('now','localtime'))",
        [],
        |r| r.get(0),
    )?;
    let mut stmt = conn.prepare(
        "WITH RECURSIVE span(day) AS (
             SELECT date(?1, '-' || ?2 || ' days')
             UNION ALL SELECT date(day, '+1 day') FROM span WHERE day < ?1
         )
         SELECT span.day,
                COALESCE(a.practised, 0) = 1 AND a.voided_at IS NULL,
                EXISTS (SELECT 1 FROM surprise_drops s WHERE s.day = span.day AND s.voided_at IS NULL)
         FROM span LEFT JOIN app_days a ON a.date = span.day
         ORDER BY span.day",
    )?;
    let days = stmt
        .query_map(params![today, span], |r| {
            let date: String = r.get(0)?;
            Ok(Day { is_today: date == today, date, practised: r.get(1)?, drop: r.get(2)? })
        })?
        .collect::<Result<Vec<_>>>()?;
    // SQLite: %w is 0 = Sunday. Shift so Monday = 0.
    let sunday_first: i64 = conn.query_row("SELECT CAST(strftime('%w', ?1) AS INTEGER)", params![today], |r| r.get(0))?;
    Ok(PracticeDays { days, today_weekday: ((sunday_first + 6) % 7) as u8 })
}

// =====================================================================
// Practice and Market
// =====================================================================

/// Someone to talk to in Practice > Chat.
#[derive(Clone, PartialEq, Debug)]
pub struct ChatCharacter {
    pub id: String,
    pub name: String,
    pub role: String,
    pub scenario: String,
    pub level: Option<String>,
    pub unlocked: bool,
}

pub fn chat_characters(conn: &Connection) -> Result<Vec<ChatCharacter>> {
    conn.prepare("SELECT id, name, role, scenario, level, unlocked_at IS NOT NULL FROM chat_characters ORDER BY rowid")?
        .query_map([], |r| {
            Ok(ChatCharacter {
                id: r.get(0)?,
                name: r.get(1)?,
                role: r.get(2)?,
                scenario: r.get(3)?,
                level: r.get(4)?,
                unlocked: r.get(5)?,
            })
        })?
        .collect()
}

/// One item stack in your bag.
#[derive(Clone, PartialEq, Debug)]
pub struct InventoryItem {
    /// 'object' (noun), 'scroll' (phrase) or 'energy' (verb)
    pub item_kind: String,
    pub term_id: String,
    pub text: String,
    pub quantity: u32,
    /// coins it would sell for today, if a price is set
    pub value: Option<u32>,
}

pub fn inventory(conn: &Connection) -> Result<Vec<InventoryItem>> {
    conn.prepare(
        "SELECT v.item_kind, v.term_id, t.text, v.quantity, v.value
         FROM v_inventory_value_today v JOIN terms t ON t.id = v.term_id
         WHERE v.quantity > 0
         ORDER BY v.item_kind, t.text",
    )?
    .query_map([], |r| {
        Ok(InventoryItem {
            item_kind: r.get(0)?,
            term_id: r.get(1)?,
            text: r.get(2)?,
            quantity: r.get::<_, i64>(3)? as u32,
            value: r.get::<_, Option<i64>>(4)?.map(|v| v as u32),
        })
    })?
    .collect()
}

// =====================================================================
// Interface text from data/strings/{en,it}.json
// =====================================================================

/// Look up a line of interface text, e.g. `ui_text(lang, "canDo.coffee")`.
/// `{n}`-style holes are left for the caller to fill. Falls back to the key.
pub fn ui_text(lang: Language, key: &str) -> String {
    let raw = match lang {
        Language::English => STRINGS_EN,
        Language::Italian => STRINGS_IT,
    };
    // parsed each call: these are small files and lookups are rare (labels, not loops)
    serde_json::from_str::<serde_json::Value>(raw)
        .ok()
        .and_then(|v| v.get(key).and_then(|s| s.as_str()).map(str::to_string))
        .unwrap_or_else(|| key.to_string())
}
