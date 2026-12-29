//! Practice reads: chat characters, the starter pack and practice rounds.

use rusqlite::{Connection, OptionalExtension, Result};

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

// ─── Starter pack and rounds ───────────────────────────────────────────────

/// The first 50 terms a new learner meets: 30 things to picture, 10 verbs,
/// 10 phrases, all A1. Ids point into the starter kit already in SQLite (the
/// kit isn't changed); their pictures come from data/pictures.json.
pub const STARTER_PACK: [&str; 50] = [
    "noun-casa", "noun-acqua", "noun-caffe", "noun-pane", "noun-latte", "noun-vino", "noun-cane", "noun-gatto",
    "noun-uomo", "noun-donna", "noun-amico", "noun-madre", "noun-padre", "noun-figlio", "noun-famiglia", "noun-mano",
    "noun-occhio", "noun-testa", "noun-bocca", "noun-libro", "noun-tavolo", "noun-sedia", "noun-letto", "noun-porta",
    "noun-finestra", "noun-cucina", "noun-bagno", "noun-citta", "noun-strada", "noun-mare",
    "verb-essere", "verb-avere", "verb-fare", "verb-andare", "verb-volere", "verb-stare", "verb-parlare", "verb-mangiare",
    "verb-bere", "verb-dormire",
    "intj-ciao", "intj-buongiorno", "intj-buonasera", "intj-arrivederci", "intj-grazie", "intj-prego", "phr-per-favore", "intj-scusa",
    "phr-come-stai", "phr-sto-bene-grazie",
];

/// One term in a practice round.
#[derive(Clone, PartialEq, Debug)]
pub struct RoundTerm {
    pub id: String,
    /// Italian, as shown: "la casa", "Ciao!"
    pub text: String,
    pub picture: String,
    /// 'locked', 'familiar' or 'mastered'
    pub status: String,
    pub points: f32,
    /// not practised before: part of the new slice
    pub is_new: bool,
}

/// What the next session holds, for the Practice card.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct SessionMix {
    pub learning: u32,
    pub new: u32,
    pub minutes: u32,
}

/// Every starter-pack term the database has, in pack order, with its progress.
pub fn pack_terms(conn: &Connection) -> Result<Vec<RoundTerm>> {
    let mut out = Vec::new();
    let mut stmt = conn.prepare(&format!("{TERM_SQL} WHERE t.id = ?1"))?;
    for id in STARTER_PACK {
        // an id this kit doesn't have, or a term with no picture, is skipped
        if let Some(term) = stmt.query_row(rusqlite::params![id], round_term).optional()?.flatten() {
            out.push(term);
        }
    }
    Ok(out)
}

/// After the starter pack: every other term that has a picture, most common first.
/// This is the ladder new words come from once the pack is used up.
pub fn ladder_terms(conn: &Connection, limit: usize) -> Result<Vec<RoundTerm>> {
    let sql = format!("{TERM_SQL} WHERE t.type <> 'helper' ORDER BY COALESCE(t.frequency_rank, 999999), t.id");
    let mut out = Vec::new();
    for term in conn.prepare(&sql)?.query_map([], round_term)? {
        if let Some(term) = term? {
            if !STARTER_PACK.contains(&term.id.as_str()) {
                out.push(term);
                if out.len() >= limit {
                    break;
                }
            }
        }
    }
    Ok(out)
}

const TERM_SQL: &str = "SELECT t.id, t.text, COALESCE(p.status, 'locked'), COALESCE(p.understanding_points, 0),
        EXISTS (SELECT 1 FROM practice_events e WHERE e.term_id = t.id)
 FROM terms t LEFT JOIN term_progress p ON p.term_id = t.id";

/// One row of TERM_SQL as a RoundTerm, or None if the term has no picture.
fn round_term(r: &rusqlite::Row<'_>) -> Result<Option<RoundTerm>> {
    let id: String = r.get(0)?;
    let Some(picture) = crate::pictures::picture(&id) else { return Ok(None) };
    Ok(Some(RoundTerm {
        id,
        text: r.get(1)?,
        picture: picture.to_string(),
        status: r.get(2)?,
        points: r.get::<_, f64>(3)? as f32,
        is_new: !r.get::<_, bool>(4)?,
    }))
}

/// A game that draws its own round.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Game {
    /// see a word, tap its picture (and back): for new and learning words
    Matching,
    /// hear a word, tap its picture: comprehension by ear
    Listening,
    /// turn over cards to find word-picture pairs: where familiar words come back
    Memory,
    /// put a sentence's words back in order
    Build,
    /// three words belong together, tap the one that doesn't
    OddOne,
    /// put a story's sentences back in order
    StoryOrder,
    /// a sentence with one word missing: pick it
    Gap,
}

impl Game {
    /// The activity saved with each answer (its first part is the "place").
    pub fn activity(self) -> &'static str {
        match self {
            Game::Matching => "match.word_picture",
            Game::Listening => "listen_tap",
            Game::Memory => "memory_flip",
            Game::Build => "build.sentence",
            Game::OddOne => "odd.one_out",
            Game::StoryOrder => "story.order",
            Game::Gap => "gap.fill",
        }
    }
}

/// A word you got right in a game waits this long before that game shows it again.
pub const COOLDOWN_MINUTES: u32 = 10;

/// Terms answered right in this game within the cooldown.
fn cooled_down(conn: &Connection, game: Game) -> Result<Vec<String>> {
    let place = game.activity().split('.').next().unwrap_or("");
    conn.prepare(
        "SELECT DISTINCT term_id FROM practice_events
         WHERE result = 'correct' AND (activity = ?1 OR activity LIKE ?1 || '.%')
           AND at >= strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-' || ?2 || ' minutes')",
    )?
    .query_map(rusqlite::params![place, COOLDOWN_MINUTES], |r| r.get(0))?
    .collect()
}

/// Pick a round from `terms` (no database), so the rules can be tested.
///
/// - Matching: new words (`new_share` of the round, all of a first round) and
///   words still being learned, fewest points first. Familiar and mastered
///   words leave Matching.
/// - Listening: like Matching (new and learning first), but familiar words
///   stay in for ear practice before any extra new words.
/// - Memory: familiar words first, then learning ones, then mastered ones.
///
/// Words in `cooled` (right in this game a moment ago) wait, unless the round
/// can't be filled without them.
pub fn choose_round(game: Game, terms: &[RoundTerm], cooled: &[String], size: usize, new_share: f32) -> Vec<RoundTerm> {
    let by_points = |mut v: Vec<RoundTerm>| {
        v.sort_by(|a, b| a.points.partial_cmp(&b.points).unwrap_or(std::cmp::Ordering::Equal));
        v
    };
    let is = |t: &RoundTerm, status: &str| t.status == status;
    let fresh: Vec<RoundTerm> = terms.iter().filter(|t| t.is_new && is(t, "locked")).cloned().collect();
    let learning = by_points(terms.iter().filter(|t| !t.is_new && is(t, "locked")).cloned().collect());
    let familiar = by_points(terms.iter().filter(|t| is(t, "familiar")).cloned().collect());
    let mastered: Vec<RoundTerm> = terms.iter().filter(|t| is(t, "mastered")).cloned().collect();

    // in order of preference; cooled words go to the back of each group
    let mut groups: Vec<Vec<RoundTerm>> = match game {
        Game::Matching => {
            let new_slots = if learning.is_empty() { size } else { ((size as f32 * new_share).round() as usize).max(1) };
            let (first_new, more_new): (Vec<_>, Vec<_>) =
                fresh.into_iter().enumerate().partition(|(i, _)| *i < new_slots);
            vec![
                first_new.into_iter().map(|(_, t)| t).collect(),
                learning,
                more_new.into_iter().map(|(_, t)| t).collect(),
            ]
        }
        Game::Listening => {
            let new_slots = if learning.is_empty() { size } else { ((size as f32 * new_share).round() as usize).max(1) };
            let (first_new, more_new): (Vec<_>, Vec<_>) =
                fresh.into_iter().enumerate().partition(|(i, _)| *i < new_slots);
            vec![
                first_new.into_iter().map(|(_, t)| t).collect(),
                learning,
                familiar,
                more_new.into_iter().map(|(_, t)| t).collect(),
                mastered,
            ]
        }
        Game::Memory => vec![familiar, learning, mastered],
        // the sentence games pick their own material (see below)
        _ => vec![familiar, learning, mastered],
    };
    let mut round: Vec<RoundTerm> = Vec::new();
    // first pass: skip cooled words; second pass: use them only to fill the round
    for allow_cooled in [false, true] {
        for group in groups.iter_mut() {
            for t in group.iter() {
                if round.len() >= size {
                    return round;
                }
                let cool = cooled.contains(&t.id);
                if cool == allow_cooled && !round.iter().any(|r| r.id == t.id) {
                    round.push(t.clone());
                }
            }
        }
    }
    round
}

/// The next round for a game, from the starter pack and then the ladder.
pub fn build_round(conn: &Connection, game: Game, size: usize, new_share: f32) -> Result<Vec<RoundTerm>> {
    let mut terms = pack_terms(conn)?;
    let pack_left = terms.iter().filter(|t| t.is_new && t.status == "locked").count();
    // words practised beyond the pack, plus fresh ones once the pack runs low
    let fresh_needed = size.saturating_sub(pack_left);
    let mut fresh_from_ladder = 0;
    for t in ladder_terms(conn, 400)? {
        if !t.is_new {
            terms.push(t);
        } else if fresh_from_ladder < fresh_needed {
            terms.push(t);
            fresh_from_ladder += 1;
        }
    }
    let cooled = cooled_down(conn, game)?;
    Ok(choose_round(game, &terms, &cooled, size, new_share))
}

/// The Practice card: what the next Matching round holds, or the next Memory
/// round when no word is left for Matching.
pub fn session_mix(conn: &Connection) -> Result<(Game, SessionMix)> {
    let mut game = Game::Matching;
    let mut round = build_round(conn, game, 10, 0.2)?;
    if round.is_empty() {
        game = Game::Memory;
        round = build_round(conn, game, 6, 0.0)?;
    }
    let new = round.iter().filter(|t| t.is_new).count() as u32;
    let learning = round.len() as u32 - new;
    // about 20 seconds a question, two questions a term
    let minutes = ((round.len() as f32 * 2.0 * 20.0) / 60.0).ceil().max(1.0) as u32;
    Ok((game, SessionMix { learning, new, minutes }))
}

/// Picks `n` other terms to show beside `answer`, spread through the list.
pub fn distractors(pool: &[RoundTerm], answer: &str, n: usize, seed: usize) -> Vec<RoundTerm> {
    let others: Vec<&RoundTerm> = pool.iter().filter(|t| t.id != answer).collect();
    if others.is_empty() {
        return Vec::new();
    }
    let step = (others.len() / n.max(1)).max(1);
    let mut picked: Vec<RoundTerm> = Vec::new();
    let mut i = seed;
    while picked.len() < n.min(others.len()) {
        let t = others[i % others.len()];
        if !picked.iter().any(|p| p.id == t.id) {
            picked.push(t.clone());
            i += step;
        } else {
            i += 1;
        }
    }
    picked
}

// ─── Sentences, stories and themes for the other games ────────────────────

/// A sentence to build or fill: its text and its words in order.
#[derive(Clone, PartialEq, Debug)]
pub struct PracticeSentence {
    pub text: String,
    pub words: Vec<String>,
}

fn words_of(text: &str) -> Vec<String> {
    text.split_whitespace().map(String::from).collect()
}

/// Whole sentences of 3 to 9 words: phrases you've unlocked or met, then
/// sentences from stories and books you've opened. Nothing too long to hold
/// in your head.
pub fn practice_sentences(conn: &Connection, root: &std::path::Path, limit: usize) -> Result<Vec<PracticeSentence>> {
    let mut out: Vec<PracticeSentence> = Vec::new();
    let mut push = |text: &str, out: &mut Vec<PracticeSentence>| {
        let text = text.trim().trim_start_matches('#').trim();
        let n = text.split_whitespace().count();
        if (3..=9).contains(&n) && text.ends_with(['.', '!', '?']) && !out.iter().any(|s| s.text == text) {
            out.push(PracticeSentence { text: text.to_string(), words: words_of(text) });
        }
    };
    let phrases: Vec<String> = conn
        .prepare(
            "SELECT t.text FROM terms t LEFT JOIN term_progress p ON p.term_id = t.id
             WHERE t.type IN ('phrase', 'idiom')
             ORDER BY COALESCE(p.status, 'locked') = 'locked', COALESCE(t.frequency_rank, 999999)",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;
    for p in phrases {
        push(&p, &mut out);
    }
    for chapter in opened_chapters(conn)? {
        if let Some(text) = crate::library::chapter_text(conn, root, &chapter) {
            for sentence in text.split_inclusive(['.', '!', '?']) {
                push(sentence, &mut out);
            }
        }
        if out.len() >= limit * 4 {
            break;
        }
    }
    Ok(out)
}

fn opened_chapters(conn: &Connection) -> Result<Vec<String>> {
    conn.prepare(
        "SELECT c.id FROM chapters c JOIN books b ON b.id = c.book_id
         WHERE b.last_opened_at IS NOT NULL
         ORDER BY b.last_opened_at DESC, c.number LIMIT 30",
    )?
    .query_map([], |r| r.get(0))?
    .collect()
}

/// Runs of 3 or 4 sentences in a row from stories you've opened, for Story order.
pub fn story_runs(conn: &Connection, root: &std::path::Path, limit: usize) -> Result<Vec<Vec<String>>> {
    let mut runs = Vec::new();
    for chapter in opened_chapters(conn)? {
        let Some(text) = crate::library::chapter_text(conn, root, &chapter) else { continue };
        let sentences: Vec<String> = text
            .split_inclusive(['.', '!', '?'])
            .map(|s| s.trim().trim_start_matches('#').trim().to_string())
            .filter(|s| s.ends_with(['.', '!', '?']) && (2..=14).contains(&s.split_whitespace().count()))
            .collect();
        for chunk in sentences.chunks(4) {
            if chunk.len() >= 3 {
                runs.push(chunk.to_vec());
            }
        }
        if runs.len() >= limit {
            break;
        }
    }
    runs.truncate(limit);
    Ok(runs)
}

/// One Odd-one-out question: four pictured words, three from one theme.
#[derive(Clone, PartialEq, Debug)]
pub struct OddSet {
    pub theme: String,
    /// the four, the odd one included
    pub items: Vec<RoundTerm>,
    pub odd: String,
}

/// Odd-one-out questions from the Vault's themes (pictured words only).
/// `seed` varies which themes and words come up.
pub fn odd_sets(conn: &Connection, count: usize, seed: u64) -> Result<Vec<OddSet>> {
    let rows: Vec<(String, String, String)> = conn
        .prepare(
            "SELECT DISTINCT th.id, th.name, st.term_id FROM shelf_themes th
             JOIN shelves s ON s.theme_id = th.id JOIN shelf_terms st ON st.shelf_id = s.id
             WHERE th.kind = 'theme' ORDER BY th.sort_order, st.term_id",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_>>()?;
    let mut by_theme: std::collections::BTreeMap<String, (String, Vec<RoundTerm>)> = Default::default();
    let mut stmt = conn.prepare(&format!("{TERM_SQL} WHERE t.id = ?1"))?;
    for (theme, name, term) in rows {
        if let Some(t) = stmt.query_row(rusqlite::params![term], round_term).optional()?.flatten() {
            let entry = by_theme.entry(theme).or_insert_with(|| (name, Vec::new()));
            if !entry.1.iter().any(|x| x.id == t.id) {
                entry.1.push(t);
            }
        }
    }
    let themes: Vec<(String, Vec<RoundTerm>)> = by_theme.into_values().filter(|(_, v)| v.len() >= 3).collect();
    if themes.len() < 2 {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let mut state = seed;
    let mut next = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize
    };
    for _ in 0..count {
        let a = next() % themes.len();
        let mut b = next() % themes.len();
        if b == a {
            b = (a + 1) % themes.len();
        }
        let (name, words) = &themes[a];
        let mut items: Vec<RoundTerm> = Vec::new();
        let start = next();
        for k in 0..words.len() {
            let w = &words[(start + k) % words.len()];
            if items.len() < 3 && !items.iter().any(|x| x.id == w.id) {
                items.push(w.clone());
            }
        }
        let others = &themes[b].1;
        let odd = others[next() % others.len()].clone();
        if items.iter().any(|x| x.id == odd.id) {
            continue;
        }
        let at = next() % 4;
        items.insert(at, odd.clone());
        out.push(OddSet { theme: name.clone(), items, odd: odd.id });
    }
    Ok(out)
}

/// A word to blank out of a sentence for Fill the gap: (word index, term id,
/// the word as written). Words from open Vault shelves come first, then words
/// still being learned, so the Vault keeps moving.
pub fn gap_word(conn: &Connection, sentence: &PracticeSentence) -> Result<Option<(usize, String, String)>> {
    let mut best: Option<(i64, usize, String, String)> = None;
    for (i, raw) in sentence.words.iter().enumerate() {
        let word: String = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_lowercase();
        if word.chars().count() < 3 {
            continue;
        }
        let found: Option<(String, i64)> = conn
            .query_row(
                "SELECT t.id,
                        (CASE COALESCE(p.status, 'locked') WHEN 'locked' THEN 0 WHEN 'familiar' THEN 2 ELSE 4 END)
                        - (EXISTS (SELECT 1 FROM shelf_terms st JOIN shelves s ON s.id = st.shelf_id
                                   WHERE st.term_id = t.id AND s.unlocked_at IS NOT NULL AND s.completed_at IS NULL))
                 FROM terms t LEFT JOIN term_progress p ON p.term_id = t.id
                 WHERE t.normalized = ?1 AND t.type = 'word' AND t.type <> 'helper'
                 ORDER BY COALESCE(t.frequency_rank, 999999) LIMIT 1",
                rusqlite::params![word],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((id, rank)) = found {
            let clean = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_string();
            if best.as_ref().map_or(true, |b| rank < b.0) {
                best = Some((rank, i, id, clean));
            }
        }
    }
    Ok(best.map(|(_, i, id, w)| (i, id, w)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(id: &str) -> RoundTerm {
        RoundTerm { id: id.into(), text: id.into(), picture: "x".into(), status: "locked".into(), points: 0.0, is_new: true }
    }

    fn with(id: &str, status: &str, points: f32, is_new: bool) -> RoundTerm {
        RoundTerm { id: id.into(), text: id.into(), picture: "x".into(), status: status.into(), points, is_new }
    }

    #[test]
    fn familiar_words_leave_matching() {
        let terms = vec![
            with("casa", "familiar", 5.0, false),
            with("cane", "locked", 2.0, false),
            with("gatto", "locked", 0.0, true),
        ];
        let round = choose_round(Game::Matching, &terms, &[], 10, 0.2);
        assert!(round.iter().all(|t| t.id != "casa"));
        assert_eq!(round.len(), 2);
    }

    #[test]
    fn familiar_words_come_back_in_memory() {
        let terms = vec![with("casa", "familiar", 5.0, false), with("cane", "locked", 2.0, false)];
        let round = choose_round(Game::Memory, &terms, &[], 6, 0.0);
        assert_eq!(round[0].id, "casa");
    }

    #[test]
    fn listening_keeps_familiar_words_for_ear_practice() {
        let terms = vec![
            with("casa", "familiar", 5.0, false),
            with("cane", "locked", 2.0, false),
            with("gatto", "locked", 0.0, true),
        ];
        let round = choose_round(Game::Listening, &terms, &[], 10, 0.2);
        assert_eq!(round.len(), 3);
        assert!(round.iter().any(|t| t.id == "casa"));
        assert!(round.iter().any(|t| t.id == "cane"));
        assert!(round.iter().any(|t| t.id == "gatto"));
    }

    #[test]
    fn cooled_words_wait_unless_needed() {
        let terms: Vec<RoundTerm> = (0..6).map(|i| with(&format!("t{i}"), "locked", i as f32, false)).collect();
        let cooled = vec!["t0".to_string(), "t1".to_string()];
        let round = choose_round(Game::Matching, &terms, &cooled, 4, 0.2);
        assert!(round.iter().all(|t| t.id != "t0" && t.id != "t1"));
        // a bigger round needs them, so they come back at the end
        let round = choose_round(Game::Matching, &terms, &cooled, 6, 0.2);
        assert_eq!(round.len(), 6);
        assert!(round[4..].iter().all(|t| t.id == "t0" || t.id == "t1"));
    }

    #[test]
    fn pack_has_fifty_different_terms() {
        let mut ids: Vec<&str> = STARTER_PACK.to_vec();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 50);
    }

    #[test]
    fn distractors_never_include_the_answer() {
        let pool: Vec<RoundTerm> = (0..10).map(|i| term(&format!("t{i}"))).collect();
        for seed in 0..20 {
            let d = distractors(&pool, "t3", 3, seed);
            assert_eq!(d.len(), 3);
            assert!(d.iter().all(|t| t.id != "t3"));
            let mut ids: Vec<&str> = d.iter().map(|t| t.id.as_str()).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), 3, "no repeats");
        }
    }
}