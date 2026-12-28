//! Vault reads: the shelf grid, a shelf's terms, search, helpers.

use rusqlite::{params, Connection, Result};
use std::collections::BTreeMap;

use crate::shared_data::{term_row, TermSummary, TERM_COLUMNS};

/// One theme on the Vault's shelf grid, showing the tier you're working on.
/// Fits a `Tile`: title = name, meta = "Tier {tier} · {known} of {total}",
/// progress = known / total, Complete when every tier is gold. "Known" is
/// familiar or mastered: for now familiar counts (speaking can't be scored yet).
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
    /// the word whose picture stands for the shelf: the first that has one
    pub picture: Option<String>,
}

impl Shelf {
    /// Words in this tier you know: familiar or mastered.
    pub fn known(&self) -> u32 {
        self.mastered + self.familiar
    }

    pub fn progress(&self) -> f32 {
        if self.total == 0 { 0.0 } else { self.known() as f32 / self.total as f32 }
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
            picture: shelf_picture(conn, &shown.theme_id),
        });
    }
    Ok(shelves)
}

/// The first word on a theme's shelves that has a picture (its term id).
fn shelf_picture(conn: &Connection, theme_id: &str) -> Option<String> {
    let ids: Vec<String> = conn
        .prepare(
            "SELECT st.term_id FROM shelf_terms st JOIN shelves s ON s.id = st.shelf_id
             WHERE s.theme_id = ?1 ORDER BY s.tier LIMIT 60",
        )
        .and_then(|mut q| q.query_map(params![theme_id], |r| r.get(0))?.collect())
        .unwrap_or_default();
    ids.into_iter().find(|id| crate::pictures::has_any(id))
}

/// A familiar word on its way to mastered, and the coins mastering it pays.
#[derive(Clone, PartialEq, Debug)]
pub struct MasteryTarget {
    pub term: TermSummary,
    pub coins: u32,
}

/// The mastering list: every familiar word (helpers left out), closest to
/// mastered first, each with its reward (`progress::mastery_reward`).
pub fn mastery_targets(conn: &Connection) -> Result<Vec<MasteryTarget>> {
    let sql = format!(
        "SELECT {TERM_COLUMNS} FROM term_progress p
         JOIN terms t ON t.id = p.term_id
         WHERE p.status = 'familiar' AND t.type <> 'helper'
         ORDER BY p.understanding_points DESC, COALESCE(t.frequency_rank, 999999), t.text"
    );
    let terms: Vec<TermSummary> = conn.prepare(&sql)?.query_map([], term_row)?.collect::<Result<_>>()?;
    Ok(terms
        .into_iter()
        .map(|term| {
            let coins = crate::progress::mastery_reward(&term.id, term.level.as_deref());
            MasteryTarget { term, coins }
        })
        .collect())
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
