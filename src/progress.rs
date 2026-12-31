// src/progress.rs
//! The mastery loop: record one practice answer and move the learner forward.
//!
//! A screen calls it inside a transaction:
//! `store::write(|tx| progress::record_answer(tx, &answer))`, then
//! `data.refresh_after_practice()`.
//!
//! What one answer does: saves a `practice_events` row, adds points to the term,
//! moves it to familiar or mastered (never back), unlocks phrases whose words are
//! all known, adds stat points and XP, and refreshes the readiness of books that
//! use any term whose status changed. Every number comes from settings.json.
//!
//! What it announces on the bus (events.rs), once the numbers are saved:
//! `XpGained`, `LevelUp`, `WordStatusChanged` (the word, and any phrase it
//! unlocked) and `TierComplete` (a shelf that turned gold).

use std::sync::OnceLock;

use rusqlite::{params, OptionalExtension, Result, Transaction};
use serde_json::Value;

const SETTINGS_JSON: &str = include_str!("./data/settings.json");
const ECONOMY_JSON: &str = include_str!("./data/economy.json");

fn rules() -> &'static Value {
    static SETTINGS: OnceLock<Value> = OnceLock::new();
    &SETTINGS.get_or_init(|| serde_json::from_str(SETTINGS_JSON).unwrap_or(Value::Null))["rules"]
}

fn economy() -> &'static Value {
    static ECONOMY: OnceLock<Value> = OnceLock::new();
    ECONOMY.get_or_init(|| serde_json::from_str(ECONOMY_JSON).unwrap_or(Value::Null))
}

fn num(v: &Value, fallback: f64) -> f64 {
    v.as_f64().unwrap_or(fallback)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Track {
    Understanding,
    Speaking,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AnswerResult {
    Correct,
    Incorrect,
    Skipped,
    Green,
    Yellow,
    Red,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Answer {
    pub term_id: String,
    /// e.g. "match.word_picture", "listen_tap", "pronounce.repeat"
    pub activity: String,
    pub track: Track,
    pub result: AnswerResult,
    /// part of the new slice of a round
    pub was_new: bool,
    pub response_ms: Option<u32>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Outcome {
    /// understanding points added to the answered term
    pub points_added: f32,
    /// (term id, "familiar" or "mastered") for every term that moved up
    pub status_changes: Vec<(String, String)>,
    pub xp_added: f32,
    /// stats that went up a level: "voice", "reading" or "ear"
    pub stat_level_ups: Vec<String>,
    pub player_level_up: bool,
    /// coins paid for level-ups (player and stats)
    pub coins_added: u32,
    /// the item a mastered term dropped, if any: "object", "scroll" or "energy"
    pub item_dropped: Option<String>,
}

fn status_rank(s: &str) -> u8 {
    match s {
        "mastered" => 2,
        "familiar" => 1,
        _ => 0,
    }
}

/// The place an activity counts as: the part before the first '.'.
pub fn place(activity: &str) -> &str {
    activity.split('.').next().unwrap_or(activity)
}

/// The stat an activity feeds: the exact activity first, then its place.
pub fn stat_for(activity: &str) -> Option<String> {
    let sources = rules()["stats"]["sources"].as_object()?;
    for key in [activity, place(activity)] {
        for (stat, list) in sources {
            if list.as_array().map(|a| a.iter().any(|v| v.as_str() == Some(key))).unwrap_or(false) {
                return Some(stat.clone());
            }
        }
    }
    None
}

/// Points needed for the next level: round(base × level ^ exponent).
pub fn level_cost(curve: &Value, level: i64) -> f64 {
    (num(&curve["base"], 20.0) * (level.max(1) as f64).powf(num(&curve["exponent"], 1.4))).round()
}

fn now(tx: &Transaction) -> Result<String> {
    tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')", [], |r| r.get(0))
}

fn ensure_progress(tx: &Transaction, term_id: &str, at: &str) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO term_progress (term_id, status, updated_at) VALUES (?1, 'locked', ?2)",
        params![term_id, at],
    )?;
    Ok(())
}

struct Progress {
    status: String,
    points: f64,
    contexts: i64,
    greens: i64,
}

fn progress_of(tx: &Transaction, term_id: &str) -> Result<Progress> {
    tx.query_row(
        "SELECT status, understanding_points, distinct_contexts, speaking_greens FROM term_progress WHERE term_id = ?1",
        params![term_id],
        |r| Ok(Progress { status: r.get(0)?, points: r.get(1)?, contexts: r.get(2)?, greens: r.get(3)? }),
    )
}

/// Move a term forward to `to` (never back). Returns the status it came from
/// when it moved; None if it was already at `to` or higher.
fn promote(tx: &Transaction, term_id: &str, to: &str, via: &str, at: &str) -> Result<Option<String>> {
    let current: String = tx.query_row("SELECT status FROM term_progress WHERE term_id = ?1", params![term_id], |r| r.get(0))?;
    if status_rank(to) <= status_rank(&current) {
        return Ok(None);
    }
    if to == "familiar" {
        tx.execute(
            "UPDATE term_progress SET status = 'familiar', familiar_via = ?1, familiar_at = ?2, updated_at = ?2 WHERE term_id = ?3",
            params![via, at, term_id],
        )?;
    } else {
        // jumping straight to mastered also fills in familiar
        tx.execute(
            "UPDATE term_progress SET status = 'mastered', mastered_via = ?1, mastered_at = ?2,
                    familiar_via = COALESCE(familiar_via, ?1), familiar_at = COALESCE(familiar_at, ?2), updated_at = ?2
             WHERE term_id = ?3",
            params![via, at, term_id],
        )?;
    }
    Ok(Some(current))
}

/// The status a term's own numbers earn.
fn earned_status(ty: &str, p: &Progress) -> &'static str {
    let m = &rules()["mastery"];
    let r = &m[ty];
    let familiar_at = num(&r["familiarAtPoints"], 3.0);
    let mastered_at = num(&r["masteredAtPoints"], 10.0);
    let contexts = num(&m["minDistinctContextsForMastery"], 3.0) as i64;
    let greens = num(&m["speakingGreensForMastery"], 5.0) as i64;
    if p.points >= mastered_at && p.contexts >= contexts && p.greens >= greens {
        "mastered"
    } else if p.points >= familiar_at {
        "familiar"
    } else {
        "locked"
    }
}

/// Phrases containing this word that now have every word known.
fn unlock_phrases(tx: &Transaction, word_id: &str, at: &str, changes: &mut Vec<(String, String)>) -> Result<()> {
    let phrases: Vec<(String, String)> = tx
        .prepare(
            "SELECT DISTINCT t.id, t.type FROM term_components c JOIN terms t ON t.id = c.phrase_term_id
             WHERE c.word_term_id = ?1",
        )?
        .query_map(params![word_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;

    for (phrase, ty) in phrases {
        if rules()["mastery"][ty.as_str()]["unlockByComponents"].as_bool() != Some(true) {
            continue;
        }
        // the weakest component decides: helpers always count as mastered
        let weakest: i64 = tx.query_row(
            "SELECT MIN(CASE WHEN w.type = 'helper' THEN 2
                             WHEN p.status = 'mastered' THEN 2
                             WHEN p.status = 'familiar' THEN 1 ELSE 0 END)
             FROM term_components c JOIN terms w ON w.id = c.word_term_id
             LEFT JOIN term_progress p ON p.term_id = w.id
             WHERE c.phrase_term_id = ?1",
            params![phrase],
            |r| r.get(0),
        )?;
        let to = match weakest {
            2 => "mastered",
            1 => "familiar",
            _ => continue,
        };
        ensure_progress(tx, &phrase, at)?;
        if let Some(from) = promote(tx, &phrase, to, "components", at)? {
            changes.push((phrase.clone(), to.to_string()));
            // the phrase moved up: announce it (events.rs)
            crate::events::emit(crate::events::AppEvent::WordStatusChanged {
                term: phrase,
                from,
                to: to.to_string(),
            });
        }
    }
    Ok(())
}

fn add_xp(tx: &Transaction, source: &str, ref_type: &str, ref_id: &str, at: &str, total: &mut f64) -> Result<()> {
    let xp = num(&rules()["playerLevel"]["xp"][source], 0.0);
    if xp <= 0.0 {
        return Ok(());
    }
    tx.execute(
        "INSERT INTO xp_events (source, xp, multiplier, ref_type, ref_id, at) VALUES (?1, ?2, 1.0, ?3, ?4, ?5)",
        params![source, xp, ref_type, ref_id, at],
    )?;
    *total += xp;
    Ok(())
}

/// Record one answer. See the top of the file.
pub fn record_answer(tx: &Transaction, answer: &Answer) -> Result<Outcome> {
    let mut out = Outcome::default();
    let ty: Option<String> = tx
        .query_row("SELECT type FROM terms WHERE id = ?1", params![answer.term_id], |r| r.get(0))
        .optional()?;
    let Some(ty) = ty else { return Ok(out) };
    if ty == "helper" {
        return Ok(out); // helpers are never practised
    }
    let at = now(tx)?;

    let understanding_hit = answer.track == Track::Understanding && answer.result == AnswerResult::Correct;
    let speaking_hit = answer.track == Track::Speaking && answer.result == AnswerResult::Green;
    let points = if understanding_hit { num(&rules()["mastery"][ty.as_str()]["pointsPerHit"], 1.0) } else { 0.0 };

    // 1. the diary
    let track = match answer.track {
        Track::Understanding => "understanding",
        Track::Speaking => "speaking",
    };
    let result = format!("{:?}", answer.result).to_lowercase();
    tx.execute(
        "INSERT INTO practice_events (term_id, activity, track, result, points, was_new, response_ms, at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![answer.term_id, answer.activity, track, result, points, answer.was_new as i64, answer.response_ms, at],
    )?;
    let event_id = tx.last_insert_rowid().to_string();
    if !understanding_hit && !speaking_hit {
        return Ok(out);
    }

    // 2. the term's numbers
    ensure_progress(tx, &answer.term_id, &at)?;
    if understanding_hit {
        tx.execute(
            "UPDATE term_progress SET understanding_points = understanding_points + ?1,
                    first_hit_at = COALESCE(first_hit_at, ?2), last_hit_at = ?2, updated_at = ?2
             WHERE term_id = ?3",
            params![points, at, answer.term_id],
        )?;
        // places: distinct counting places among correct understanding answers
        let places: Vec<String> = tx
            .prepare(
                "SELECT DISTINCT activity FROM practice_events
                 WHERE term_id = ?1 AND track = 'understanding' AND result = 'correct'",
            )?
            .query_map(params![answer.term_id], |r| r.get(0))?
            .collect::<Result<_>>()?;
        let counting = rules()["contexts"]["countAsContext"].as_array().cloned().unwrap_or_default();
        let mut distinct: Vec<&str> = places
            .iter()
            .map(|a| place(a))
            .filter(|p| counting.iter().any(|c| c.as_str() == Some(*p)))
            .collect();
        distinct.sort();
        distinct.dedup();
        tx.execute(
            "UPDATE term_progress SET distinct_contexts = ?1 WHERE term_id = ?2",
            params![distinct.len() as i64, answer.term_id],
        )?;
        out.points_added = points as f32;
    }
    if speaking_hit {
        tx.execute(
            "UPDATE term_progress SET speaking_greens = speaking_greens + 1, updated_at = ?1 WHERE term_id = ?2",
            params![at, answer.term_id],
        )?;
    }

    // 3. status, only forward
    let p = progress_of(tx, &answer.term_id)?;
    let earned = earned_status(&ty, &p);
    if status_rank(earned) > status_rank(&p.status) {
        if let Some(from) = promote(tx, &answer.term_id, earned, "hits", &at)? {
            out.status_changes.push((answer.term_id.clone(), earned.to_string()));
            // the word moved up: announce it (events.rs)
            crate::events::emit(crate::events::AppEvent::WordStatusChanged {
                term: answer.term_id.clone(),
                from,
                to: earned.to_string(),
            });
        }
    }

    // 4. phrases unlocked by their words
    if ty == "word" && !out.status_changes.is_empty() {
        unlock_phrases(tx, &answer.term_id, &at, &mut out.status_changes)?;
    }

    // 5. stat points
    let mut xp = 0.0;
    if let Some(stat) = stat_for(&answer.activity) {
        let s = &rules()["stats"];
        let gain = if understanding_hit { num(&s["pointsPerHit"], 1.0) } else { num(&s["pointsPerGreenSentence"], 3.0) };
        tx.execute(
            "INSERT INTO stats (stat, level, points, total, updated_at) VALUES (?1, 1, 0, 0, ?2)
             ON CONFLICT(stat) DO NOTHING",
            params![stat, at],
        )?;
        tx.execute(
            "UPDATE stats SET points = points + ?1, total = total + ?1, updated_at = ?2 WHERE stat = ?3",
            params![gain, at, stat],
        )?;
        let (mut level, mut pts): (i64, f64) =
            tx.query_row("SELECT level, points FROM stats WHERE stat = ?1", params![stat], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut ups = 0;
        while pts >= level_cost(&s["levelCurve"], level) {
            pts -= level_cost(&s["levelCurve"], level);
            level += 1;
            ups += 1;
        }
        if ups > 0 {
            tx.execute("UPDATE stats SET level = ?1, points = ?2 WHERE stat = ?3", params![level, pts, stat])?;
            for _ in 0..ups {
                add_xp(tx, "stat_level_up", "stat", &stat, &at, &mut xp)?;
                out.stat_level_ups.push(stat.clone());
            }
        }
    }

    // 6. XP
    if understanding_hit {
        add_xp(tx, "hit", "practice_event", &event_id, &at, &mut xp)?;
    }
    if speaking_hit {
        add_xp(tx, "green_sentence", "practice_event", &event_id, &at, &mut xp)?;
    }
    for (term, status) in &out.status_changes {
        let source = if status == "mastered" { "term_mastered" } else { "term_familiar" };
        add_xp(tx, source, "term", term, &at, &mut xp)?;
    }
    if xp > 0.0 {
        tx.execute("UPDATE player SET xp = xp + ?1, xp_total = xp_total + ?1 WHERE id = 1", params![xp])?;
        let curve = &rules()["playerLevel"]["levelCurve"];
        let (mut level, mut have): (i64, f64) =
            tx.query_row("SELECT level, xp FROM player WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let start = level;
        while have >= level_cost(curve, level) {
            have -= level_cost(curve, level);
            level += 1;
        }
        if level > start {
            tx.execute("UPDATE player SET level = ?1, xp = ?2 WHERE id = 1", params![level, have])?;
            out.player_level_up = true;
            // the new level: announce it (events.rs)
            crate::events::emit(crate::events::AppEvent::LevelUp { level: level as u32 });
        }
    }
    out.xp_added = xp as f32;
    if xp > 0.0 {
        let gained = xp.round() as u32;
        if gained > 0 {
            // XP gained: announce it (events.rs)
            crate::events::emit(crate::events::AppEvent::XpGained { amount: gained });
        }
    }

    // 7. books that use a term that moved up
    for (term, _) in &out.status_changes {
        crate::library::refresh_readiness_for_term(tx, term)?;
    }

    // 8. a mastered term may drop an item to sell in the Market
    out.item_dropped = roll_drop(tx, &answer.term_id, &answer.activity, speaking_hit, &event_id, &at)?;

    // 9. shelf tiers whose words are all known turn gold, pay out, and open the next tier
    let shelf_coins = settle_shelves(tx)?;

    // 10. coins for every level reached and word mastered (pays any missed before, too)
    out.coins_added = settle_rewards(tx)? + shelf_coins;
    Ok(out)
}

/// The item a term drops: noun → object, phrase or idiom → scroll, verb → energy.
fn item_kind(tx: &Transaction, term_id: &str) -> Result<Option<&'static str>> {
    let (ty, pos): (String, String) =
        tx.query_row("SELECT type, part_of_speech FROM terms WHERE id = ?1", params![term_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(match (ty.as_str(), pos.as_str()) {
        ("phrase", _) | ("idiom", _) => Some("scroll"),
        ("word", "noun") => Some("object"),
        ("word", "verb") => Some("energy"),
        _ => None,
    })
}

/// A number in [0, 1) from the answer's id and the clock.
fn roll(seed: &str) -> f64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ nanos;
    for b in seed.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Mastered terms drop items when practised (economy.drops): a chance on a
/// right answer, always on a green sentence, at most maxDropsPerTermPerDay.
fn roll_drop(tx: &Transaction, term_id: &str, activity: &str, green: bool, event_id: &str, at: &str) -> Result<Option<String>> {
    let drops = &economy()["drops"];
    let excluded = drops["excludeActivities"].as_array().map(|a| a.iter().any(|v| v.as_str() == Some(place(activity)))).unwrap_or(false);
    let status: String = tx.query_row("SELECT status FROM term_progress WHERE term_id = ?1", params![term_id], |r| r.get(0))?;
    if excluded || status != "mastered" {
        return Ok(None);
    }
    let Some(kind) = item_kind(tx, term_id)? else { return Ok(None) };
    let today: i64 = tx.query_row(
        "SELECT COUNT(*) FROM ledger WHERE action = 'drop' AND term_id = ?1
         AND date(at, 'localtime') = date('now', 'localtime')",
        params![term_id],
        |r| r.get(0),
    )?;
    if today >= num(&drops["maxDropsPerTermPerDay"], 5.0) as i64 {
        return Ok(None);
    }
    let chance = if green { 1.0 } else { num(&drops["onCorrectHit"][kind], 0.2) };
    if roll(&format!("{event_id}{term_id}")) >= chance {
        return Ok(None);
    }
    tx.execute(
        "INSERT INTO inventory (item_kind, term_id, quantity, first_obtained_at) VALUES (?1, ?2, 1, ?3)
         ON CONFLICT(item_kind, term_id) DO UPDATE SET quantity = quantity + 1",
        params![kind, term_id, at],
    )?;
    tx.execute(
        "INSERT INTO ledger (at, action, item_kind, term_id, quantity, coins_delta, ref_type, ref_id)
         VALUES (?1, 'drop', ?2, ?3, 1, 0, 'practice_event', ?4)",
        params![at, kind, term_id, event_id],
    )?;
    Ok(Some(kind.to_string()))
}

/// Pay coins for every player level and stat level reached that hasn't been
/// paid yet (economy.playerLevelRewards and levelUpRewards). Safe to call any
/// time: each level is paid once, found by its ledger row. Returns coins paid.
pub fn settle_rewards(tx: &Transaction) -> Result<u32> {
    let at = now(tx)?;
    let mut paid: i64 = 0;
    let mut pay = |coins: i64, ref_type: &str, ref_id: String| -> Result<()> {
        let done: i64 = tx.query_row(
            "SELECT COUNT(*) FROM ledger WHERE action = 'levelup_reward' AND ref_type = ?1 AND ref_id = ?2",
            params![ref_type, ref_id],
            |r| r.get(0),
        )?;
        if done == 0 && coins > 0 {
            tx.execute("UPDATE player SET coins = coins + ?1 WHERE id = 1", params![coins])?;
            tx.execute(
                "INSERT INTO ledger (at, action, coins_delta, ref_type, ref_id) VALUES (?1, 'levelup_reward', ?2, ?3, ?4)",
                params![at, coins, ref_type, ref_id],
            )?;
            paid += coins;
        }
        Ok(())
    };

    // player levels: coinsBase + coinsPerLevel × level, from level 2 up
    let level: i64 = tx.query_row("SELECT level FROM player WHERE id = 1", [], |r| r.get(0))?;
    let p = &economy()["playerLevelRewards"];
    for l in 2..=level {
        let coins = num(&p["coinsBase"], 30.0) as i64 + num(&p["coinsPerLevel"], 5.0) as i64 * l;
        pay(coins, "player", l.to_string())?;
    }

    // every fifth player level: a loot box, once
    let at_box = now(tx)?;
    for l in (5..=level).step_by(5) {
        let given: i64 = tx.query_row(
            "SELECT COUNT(*) FROM ledger WHERE action = 'levelup_reward' AND ref_type = 'box' AND ref_id = ?1",
            params![l.to_string()],
            |r| r.get(0),
        )?;
        if given == 0 {
            crate::screens::market::data::add_boxes(tx, num(&economy()["lootBox"]["everyFifthLevel"], 1.0) as i64)?;
            tx.execute(
                "INSERT INTO ledger (at, action, coins_delta, ref_type, ref_id) VALUES (?1, 'levelup_reward', 0, 'box', ?2)",
                params![at_box, l.to_string()],
            )?;
        }
    }

    // stat levels: a flat amount each
    let stat_coins = num(&economy()["levelUpRewards"]["coins"], 20.0) as i64;
    let stats: Vec<(String, i64)> = tx
        .prepare("SELECT stat, level FROM stats")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    for (stat, level) in stats {
        for l in 2..=level {
            pay(stat_coins, "stat", format!("{stat}:{l}"))?;
        }
    }

    // mastering a word: its own bonus (see `mastery_reward`), once per word
    let mastered: Vec<(String, Option<String>)> = tx
        .prepare("SELECT p.term_id, t.level FROM term_progress p JOIN terms t ON t.id = p.term_id WHERE p.status = 'mastered'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    for (term, level) in mastered {
        pay(mastery_reward(&term, level.as_deref()) as i64, "mastered", term)?;
    }
    Ok(paid as u32)
}

/// Spoken greens a word needs for mastery (rules: mastery.speakingGreensForMastery).
pub fn speaking_greens_needed() -> i64 {
    num(&rules()["mastery"]["speakingGreensForMastery"], 5.0) as i64
}

/// Coins for mastering a word. Harder words pay more: a range per level
/// (economy.masteryReward), and within it a fixed amount per word, in steps
/// of 5, so the Vault can show it before you get there and it never changes.
pub fn mastery_reward(term_id: &str, level: Option<&str>) -> u32 {
    let table = &economy()["masteryReward"];
    let (lo_default, hi_default) = match level {
        Some("A1") => (20.0, 40.0),
        Some("A2") => (40.0, 80.0),
        Some("B1") => (80.0, 120.0),
        Some(_) => (100.0, 150.0),
        None => (15.0, 30.0),
    };
    let range = &table[level.unwrap_or("none")];
    let lo = num(&range["min"], lo_default) as u32;
    let hi = (num(&range["max"], hi_default) as u32).max(lo);
    let step = (num(&table["step"], 5.0) as u32).max(1);
    // FNV-1a of the id: the same word always gets the same amount
    let mut hash: u32 = 0x811c_9dc5;
    for byte in term_id.bytes() {
        hash = (hash ^ byte as u32).wrapping_mul(0x0100_0193);
    }
    let steps = (hi - lo) / step + 1;
    lo + (hash % steps) * step
}

/// Shelf tiers: a tier turns gold once most of its words (economy
/// shelfRewards.goldShare, 75%) are familiar or mastered, at least one.
/// Gold tiers pay economy.shelfRewards coins once, and open the next tier of
/// the same theme. Returns coins paid.
pub fn settle_shelves(tx: &Transaction) -> Result<u32> {
    let at = now(tx)?;
    let share = num(&economy()["shelfRewards"]["goldShare"], 0.75);
    let done: Vec<(String, i64, i64)> = tx
        .prepare(
            "SELECT v.id, v.total, s.tier FROM v_shelf_progress v JOIN shelves s ON s.id = v.id
             WHERE s.unlocked_at IS NOT NULL AND s.completed_at IS NULL
               AND v.total > 0 AND v.mastered + v.familiar >= 1
               AND (v.mastered + v.familiar) >= ?1 * v.total",
        )?
        .query_map(params![share], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_>>()?;
    let rewards = &economy()["shelfRewards"];
    let per_term = num(&rewards["coinsPerTerm"], 3.0) as i64;
    let min_coins = num(&rewards["minCoins"], 10.0) as i64;
    let mut paid: i64 = 0;
    for (shelf, total, tier) in done {
        let coins = (per_term * total).max(min_coins);
        tx.execute(
            "UPDATE shelves SET completed_at = ?1, reward_claimed_at = ?1 WHERE id = ?2",
            params![at, shelf],
        )?;
        tx.execute("UPDATE player SET coins = coins + ?1 WHERE id = 1", params![coins])?;
        tx.execute(
            "INSERT INTO ledger (at, action, coins_delta, ref_type, ref_id) VALUES (?1, 'shelf_reward', ?2, 'shelf', ?3)",
            params![at, coins, shelf],
        )?;
        // and a loot box
        let boxes = num(&economy()["lootBox"]["perShelfGold"], 1.0) as i64;
        crate::screens::market::data::add_boxes(tx, boxes)?;
        paid += coins;
        // queue the celebration (shelf_party.rs plays it)
        crate::shelf_party::queue(tx, &shelf, coins as u32, boxes as u32)?;
        // the tier turned gold: announce it (events.rs)
        crate::events::emit(crate::events::AppEvent::TierComplete { shelf, tier: tier as u32 });
    }
    // the tier after a gold one opens
    tx.execute(
        "UPDATE shelves SET unlocked_at = ?1
         WHERE unlocked_at IS NULL AND EXISTS (
             SELECT 1 FROM shelves prev
             WHERE prev.theme_id = shelves.theme_id AND prev.tier = shelves.tier - 1 AND prev.completed_at IS NOT NULL)",
        params![at],
    )?;
    Ok(paid as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harder_words_pay_more_for_mastery() {
        for id in ["noun-casa", "verb-andare", "word-spiaggia", "noun-cane"] {
            let a1 = mastery_reward(id, Some("A1"));
            let a2 = mastery_reward(id, Some("A2"));
            assert!((20..=40).contains(&a1), "{id} {a1}");
            assert!((40..=80).contains(&a2), "{id} {a2}");
            assert_eq!(a1 % 5, 0);
            // never changes for the same word
            assert_eq!(a1, mastery_reward(id, Some("A1")));
        }
        // different words get different amounts (not all the same)
        let amounts: std::collections::HashSet<u32> =
            ["noun-casa", "verb-andare", "noun-cane", "noun-pane", "verb-bere", "noun-mare"]
                .iter()
                .map(|id| mastery_reward(id, Some("A1")))
                .collect();
        assert!(amounts.len() > 1);
    }

    #[test]
    fn places_are_the_part_before_the_dot() {
        assert_eq!(place("match.word_picture"), "match");
        assert_eq!(place("listen_tap"), "listen_tap");
    }

    #[test]
    fn stats_come_from_the_rules() {
        assert_eq!(stat_for("match.word_picture").as_deref(), Some("reading"));
        assert_eq!(stat_for("listen_tap").as_deref(), Some("ear"));
        assert_eq!(stat_for("pronounce.repeat").as_deref(), Some("voice"));
        assert_eq!(stat_for("nothing"), None);
    }

    #[test]
    fn level_costs_follow_the_curve() {
        let curve = serde_json::json!({ "base": 20, "exponent": 1.4 });
        assert_eq!(level_cost(&curve, 1), 20.0);
        assert_eq!(level_cost(&curve, 2), 53.0); // 20 × 2^1.4 = 52.8
    }
}