//! db.rs — create the SQLite database and load the starter kit on first launch.
//!
//! Put this file at `src/db.rs` and the kit's data folder at `data/` in your project root:
//!   data/schema.sql  data/starter-kit.json  data/everyday-it-2000.json  data/settings.json  data/economy.json
//! The data files are built INTO the app with `include_str!`, so nothing has to be read
//! from the Android file system. Only the database file itself lives on disk.
//!
//! Cargo.toml:
//!   rusqlite   = { version = "0.32", features = ["bundled"] }   # "bundled" = SQLite comes built in (needed on Android)
//!   serde      = { version = "1", features = ["derive"] }
//!   serde_json = "1"
//!
//! Use:
//!   mod db;
//!   let mut conn = db::open(&db_path)?;      // db_path = <app's private folder>/app.sqlite
//!   db::ensure_ready(&mut conn)?;            // first launch: makes tables + loads words. Later launches: does nothing.

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Deserialize;
use std::error::Error;
use std::path::Path;

const SCHEMA: &str = include_str!("../data/schema.sql");
const STARTER_KIT: &str = include_str!("../data/starter-kit.json");
const EVERYDAY: &str = include_str!("../data/everyday-it-2000.json");
const SETTINGS: &str = include_str!("../data/settings.json");
const ECONOMY: &str = include_str!("../data/economy.json");

type AnyResult<T> = Result<T, Box<dyn Error>>;

// ---------------------------------------------------------------------------
// Shapes of the JSON files (only the fields the loader needs)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct Kit {
    kit: KitMeta,
    terms: Vec<KitTerm>,
    #[serde(default)]
    helpers: Vec<KitTerm>,
    #[serde(rename = "canDo", default)]
    can_do: Vec<CanDo>,
    #[serde(rename = "shelfThemes", default)]
    shelf_themes: Vec<ShelfTheme>,
    #[serde(rename = "chatCharacters", default)]
    chat_characters: Vec<ChatCharacter>,
}

#[derive(Deserialize)]
struct KitMeta {
    id: String,
    #[serde(default)]
    links: Links,
}

#[derive(Deserialize, Default)]
struct Links {
    everyday: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KitTerm {
    id: String,
    #[serde(rename = "type")]
    kind: String, // word | phrase | idiom | helper
    text: String,
    normalized: String,
    part_of_speech: String,
    level: Option<String>,
    level_source: String,
    frequency_rank: Option<i64>,
    root: Option<String>,
    gender: Option<String>,
    article: Option<String>,
    number: Option<String>,
    #[serde(default)]
    components: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct CanDo {
    id: String,
    #[serde(rename = "labelKey")]
    label_key: String,
    requires: Vec<String>,
}

#[derive(Deserialize)]
struct ShelfTheme {
    id: String,
    name: String,
    kind: String,
    tiers: Vec<Vec<String>>,
}

#[derive(Deserialize)]
struct ChatCharacter {
    id: String,
    name: String,
    role: String,
    scenario: String,
    level: Option<String>,
    #[serde(rename = "unlockedAtStart")]
    unlocked_at_start: bool,
}

#[derive(Deserialize)]
struct Everyday {
    list: EverydayList,
    words: Vec<EverydayWord>,
    terms: Vec<KitTerm>,
    helpers: Vec<KitTerm>,
}

#[derive(Deserialize)]
struct EverydayList {
    id: String,
    #[serde(rename = "shelfTheme")]
    shelf_theme: ThemeMeta,
}

#[derive(Deserialize)]
struct ThemeMeta {
    id: String,
    name: String,
    kind: String,
}

#[derive(Deserialize)]
struct EverydayWord {
    #[serde(rename = "termId")]
    term_id: String,
}

#[derive(Deserialize)]
struct Economy {
    unlockables: Vec<Unlockable>,
}

#[derive(Deserialize)]
struct Unlockable {
    id: String,
    #[serde(default)]
    owned_by_default: bool,
}

// ---------------------------------------------------------------------------
// Public functions
// ---------------------------------------------------------------------------

/// Open (or create) the database file.
pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    // WAL = safer, faster saves. This PRAGMA answers with a row, so read it with query_row.
    let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    Ok(conn)
}

/// First launch: create every table and load the starter kit + linked files.
/// Every later launch: does nothing. Returns true if it loaded the kit just now.
pub fn ensure_ready(conn: &mut Connection) -> AnyResult<bool> {
    let has_tables: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'meta'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if has_tables.is_none() {
        // makes the empty "spreadsheet tabs"; PRAGMA lines are handled in open()
        let schema: String = SCHEMA
            .lines()
            .filter(|l| !l.trim_start().starts_with("PRAGMA"))
            .collect::<Vec<_>>()
            .join("\n");
        conn.execute_batch(&schema)?;
    }
    let loaded: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'starter_kit_id'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if loaded.is_some() {
        return Ok(false); // already done on an earlier launch
    }
    let tx = conn.transaction()?; // all or nothing: a crash halfway leaves the database empty, not half-filled
    load_everything(&tx)?;
    tx.commit()?;
    Ok(true)
}

// ---------------------------------------------------------------------------
// Loader (same steps as tools/load_starter.py and spec page 01)
// ---------------------------------------------------------------------------

fn load_everything(tx: &Transaction) -> AnyResult<()> {
    let kit: Kit = serde_json::from_str(STARTER_KIT)?;
    let economy: Economy = serde_json::from_str(ECONOMY)?;
    let settings: serde_json::Value = serde_json::from_str(SETTINGS)?;
    let now: String = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| {
        r.get(0)
    })?;

    let tier_sizes: Vec<usize> = settings["rules"]["vault"]["tierSizes"]
        .as_array()
        .ok_or("settings.rules.vault.tierSizes missing")?
        .iter()
        .filter_map(|v| v.as_u64().map(|n| n as usize))
        .collect();
    let language = settings["language"]["target"]
        .as_str()
        .unwrap_or("it")
        .to_string();

    // 1. Terms and helpers, without roots first (a root must exist before something points to it)
    let all_terms: Vec<&KitTerm> = kit.terms.iter().chain(kit.helpers.iter()).collect();
    for t in &all_terms {
        insert_term(tx, t, &now)?;
    }
    // 2. Roots, phrase components, sources, tags, progress
    for t in &all_terms {
        if let Some(root) = &t.root {
            tx.execute(
                "UPDATE terms SET root_term_id = ?1 WHERE id = ?2",
                params![root, t.id],
            )?;
        }
        for (pos, word_id) in t.components.iter().enumerate() {
            tx.execute(
                "INSERT INTO term_components (phrase_term_id, position, word_term_id) VALUES (?1, ?2, ?3)",
                params![t.id, pos as i64, word_id],
            )?;
        }
        tx.execute(
            "INSERT INTO term_sources (term_id, source_type, source_id, added_at) VALUES (?1, 'starter', ?2, ?3)",
            params![t.id, kit.kit.id, now],
        )?;
        for tag in &t.tags {
            tx.execute(
                "INSERT INTO term_tags (term_id, tag) VALUES (?1, ?2)",
                params![t.id, tag],
            )?;
        }
        if t.kind != "helper" {
            // helpers get no progress row: never practised, always known
            tx.execute(
                "INSERT INTO term_progress (term_id, updated_at) VALUES (?1, ?2)",
                params![t.id, now],
            )?;
        }
    }

    // 3. Shelves: one theme, split into tiers (tier 1 open now)
    for (order, theme) in kit.shelf_themes.iter().enumerate() {
        insert_theme(
            tx,
            &theme.id,
            &theme.name,
            &theme.kind,
            order as i64,
            &theme.tiers,
            &now,
        )?;
    }

    // 4. "You can now" wins, chat characters, single rows
    for c in &kit.can_do {
        tx.execute(
            "INSERT INTO can_do (id, label_key, source) VALUES (?1, ?2, 'starter')",
            params![c.id, c.label_key],
        )?;
        for term_id in &c.requires {
            tx.execute(
                "INSERT INTO can_do_terms (can_do_id, term_id) VALUES (?1, ?2)",
                params![c.id, term_id],
            )?;
        }
    }
    for ch in &kit.chat_characters {
        let unlocked: Option<&str> = if ch.unlocked_at_start {
            Some(now.as_str())
        } else {
            None
        };
        tx.execute(
            "INSERT INTO chat_characters (id, name, role, scenario, level, unlocked_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![ch.id, ch.name, ch.role, ch.scenario, ch.level, unlocked],
        )?;
    }
    tx.execute("INSERT INTO graduation (id) VALUES (1)", [])?;
    tx.execute(
        "INSERT INTO clock_guard (id, last_seen_at) VALUES (1, ?1)",
        params![now],
    )?;
    tx.execute(
        "INSERT INTO player (id, timezone, created_at) VALUES (1, 'America/New_York', ?1)",
        params![now],
    )?;
    for stat in ["voice", "reading", "ear"] {
        tx.execute(
            "INSERT INTO stats (stat, updated_at) VALUES (?1, ?2)",
            params![stat, now],
        )?;
    }
    for u in economy.unlockables.iter().filter(|u| u.owned_by_default) {
        tx.execute(
            "INSERT INTO unlockables_owned (unlockable_id, acquired_at, via) VALUES (?1, ?2, 'levelup')",
            params![u.id, now],
        )?;
    }

    // 5. Linked file: the everyday word list
    if kit.kit.links.everyday.is_some() {
        load_everyday(tx, &tier_sizes, &now)?;
    }

    // 6. Mark as loaded
    for (key, value) in [
        ("schema_version", "1"),
        ("starter_kit_id", kit.kit.id.as_str()),
        ("starter_kit_loaded_at", now.as_str()),
        ("target_language", language.as_str()),
    ] {
        tx.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
    }
    Ok(())
}

fn load_everyday(tx: &Transaction, tier_sizes: &[usize], now: &str) -> AnyResult<()> {
    let ev: Everyday = serde_json::from_str(EVERYDAY)?;
    let mut new_ids: Vec<String> = Vec::new();
    for t in ev.helpers.iter().chain(ev.terms.iter()) {
        // never duplicate: skip a term that already exists with the same text and part of speech
        let exists: Option<String> = tx
            .query_row(
                "SELECT id FROM terms WHERE normalized = ?1 AND part_of_speech = ?2",
                params![t.normalized, t.part_of_speech],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            continue;
        }
        insert_term(tx, t, now)?;
        if t.kind != "helper" {
            tx.execute(
                "INSERT INTO term_progress (term_id, updated_at) VALUES (?1, ?2)",
                params![t.id, now],
            )?;
            new_ids.push(t.id.clone());
        }
    }
    for w in &ev.words {
        tx.execute(
            "INSERT OR IGNORE INTO term_sources (term_id, source_type, source_id, added_at) VALUES (?1, 'manual', ?2, ?3)",
            params![w.term_id, ev.list.id, now],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO term_tags (term_id, tag) VALUES (?1, 'everyday')",
            params![w.term_id],
        )?;
    }
    let order: i64 = tx.query_row("SELECT COUNT(*) FROM shelf_themes", [], |r| r.get(0))?;
    let tiers = split_tiers(&new_ids, tier_sizes);
    let th = &ev.list.shelf_theme;
    insert_theme(tx, &th.id, &th.name, &th.kind, order, &tiers, now)?;
    tx.execute(
        "INSERT INTO meta (key, value) VALUES ('everyday_list_id', ?1)",
        params![ev.list.id],
    )?;
    Ok(())
}

fn insert_term(tx: &Transaction, t: &KitTerm, now: &str) -> rusqlite::Result<usize> {
    tx.execute(
        "INSERT INTO terms (id, type, text, normalized, part_of_speech, level, level_source, frequency_rank,
                            gender, article, grammatical_number, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            t.id, t.kind, t.text, t.normalized, t.part_of_speech, t.level, t.level_source, t.frequency_rank,
            t.gender, t.article, t.number, now
        ],
    )
}

fn insert_theme(
    tx: &Transaction,
    id: &str,
    name: &str,
    kind: &str,
    order: i64,
    tiers: &[Vec<String>],
    now: &str,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO shelf_themes (id, name, kind, sort_order, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, name, kind, order, now],
    )?;
    for (i, term_ids) in tiers.iter().enumerate() {
        let tier = i as i64 + 1;
        let shelf_id = format!("{}-t{}", id.replacen("theme-", "shelf-", 1), tier);
        let unlocked: Option<&str> = if tier == 1 { Some(now) } else { None };
        tx.execute(
            "INSERT INTO shelves (id, theme_id, tier, unlocked_at, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![shelf_id, id, tier, unlocked, now],
        )?;
        for term_id in term_ids {
            tx.execute(
                "INSERT INTO shelf_terms (shelf_id, term_id) VALUES (?1, ?2)",
                params![shelf_id, term_id],
            )?;
        }
    }
    Ok(())
}

/// 2, 5, 11, 20 … ; a leftover smaller than half its tier size joins the tier before it.
fn split_tiers(ids: &[String], sizes: &[usize]) -> Vec<Vec<String>> {
    let mut tiers: Vec<Vec<String>> = Vec::new();
    let (mut i, mut k) = (0usize, 0usize);
    while i < ids.len() {
        let size = sizes[k.min(sizes.len() - 1)];
        let end = (i + size).min(ids.len());
        tiers.push(ids[i..end].to_vec());
        i = end;
        k += 1;
    }
    if tiers.len() > 1 {
        let last_size = sizes[(tiers.len() - 1).min(sizes.len() - 1)];
        if tiers
            .last()
            .map(|t| t.len() * 2 < last_size)
            .unwrap_or(false)
        {
            let last = tiers.pop().unwrap();
            tiers.last_mut().unwrap().extend(last);
        }
    }
    tiers
}

// ---------------------------------------------------------------------------
// Tests: `cargo test` — loads everything into a database in memory and checks the numbers
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        assert!(ensure_ready(&mut conn).unwrap());
        conn
    }

    fn count(conn: &Connection, sql: &str) -> i64 {
        conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn loads_the_whole_kit() {
        let conn = fresh();
        assert_eq!(
            count(&conn, "SELECT COUNT(*) FROM terms WHERE type <> 'helper'"),
            2254
        );
        assert_eq!(
            count(&conn, "SELECT COUNT(DISTINCT word) FROM v_unique_words"),
            2218
        );
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM v_helpers"), 62);
        assert_eq!(
            count(
                &conn,
                "SELECT COUNT(*) FROM term_tags WHERE tag = 'everyday'"
            ),
            2000
        );
        assert_eq!(
            count(
                &conn,
                "SELECT COUNT(*) FROM term_progress WHERE status <> 'locked'"
            ),
            0
        );
        assert_eq!(
            count(&conn, "SELECT COUNT(*) FROM terms t WHERE type <> 'helper' AND NOT EXISTS (SELECT 1 FROM shelf_terms s WHERE s.term_id = t.id)"),
            0
        );
    }

    #[test]
    fn second_launch_does_nothing() {
        let mut conn = fresh();
        assert!(!ensure_ready(&mut conn).unwrap());
        assert_eq!(
            count(&conn, "SELECT COUNT(*) FROM terms WHERE type <> 'helper'"),
            2254
        );
    }

    #[test]
    fn status_never_goes_backwards() {
        let conn = fresh();
        conn.execute(
            "UPDATE term_progress SET status = 'mastered' WHERE term_id = 'noun-mare'",
            [],
        )
        .unwrap();
        let back = conn.execute(
            "UPDATE term_progress SET status = 'familiar' WHERE term_id = 'noun-mare'",
            [],
        );
        assert!(back.is_err());
    }

    #[test]
    fn phrase_links_to_its_words() {
        let conn = fresh();
        let words: String = conn
            .query_row(
                "SELECT group_concat(word_term_id, ',') FROM (SELECT word_term_id FROM term_components WHERE phrase_term_id = 'phr-dov-e-il-bagno' ORDER BY position)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(words, "adv-dove,verb-e,art-il,noun-bagno");
    }
}
