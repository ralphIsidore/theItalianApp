//! speaking.rs — scoring what you say against what you should say.
//!
//! The pronunciation model (models.rs, wav2vec2 XLSR-53 espeak) hears IPA
//! sounds. This file turns the Italian text into the sounds it should have
//! (Italian spelling is regular enough for rules), lines the two up, and
//! colours each word green, yellow or red. It also picks what to say: the
//! phrases from the word list (and phrase packs) and sentences from books
//! you've read, each with a familiar word that still needs spoken greens.

use rusqlite::{params, Connection, Result};
use std::collections::HashSet;
use std::path::Path;

// ---------- Italian text → sounds ----------

/// One word of the target text and the sounds it should have.
#[derive(Clone, PartialEq, Debug)]
pub struct WordSounds {
    /// as written ("Grazie")
    pub word: String,
    /// coarse sounds (see `coarse`), one char each
    pub sounds: Vec<char>,
}

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u')
}

/// Accented letters to plain ones ("perché" → "perche").
fn plain(c: char) -> char {
    match c {
        'à' | 'á' => 'a',
        'è' | 'é' => 'e',
        'ì' | 'í' | 'î' => 'i',
        'ò' | 'ó' => 'o',
        'ù' | 'ú' => 'u',
        other => other,
    }
}

/// The sounds of one Italian word, in the coarse alphabet `coarse` uses.
/// Rules: c/g soft before e and i (a silent i after them only softens),
/// ch/gh hard, sc(i) = ʃ, gn = ɲ, gli = ʎ, qu = kw, h silent, z = ts,
/// doubled letters count once.
pub fn italian_sounds(word: &str) -> Vec<char> {
    let letters: Vec<char> = word
        .to_lowercase()
        .chars()
        .map(plain)
        .filter(|c| c.is_alphabetic())
        .collect();
    let at = |i: usize| letters.get(i).copied().unwrap_or(' ');
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < letters.len() {
        let c = letters[i];
        let next = at(i + 1);
        let after = at(i + 2);
        let soft = matches!(next, 'e' | 'i');
        let (sound, step): (&str, usize) = match c {
            // sci + vowel: the i only softens ("sciarpa" → ʃarpa)
            's' if next == 'c' && after == 'i' && is_vowel(at(i + 3)) => ("ʃ", 3),
            's' if next == 'c' && matches!(after, 'e' | 'i') => ("ʃ", 2),
            // a doubled z ("pizza"): one ts
            'z' if next == 'z' => ("", 1),
            // a doubled soft c or g ("ghiaccio", "oggi"): the pair is one sound
            'c' if next == 'c' && matches!(after, 'e' | 'i') => ("", 1),
            'g' if next == 'g' && matches!(after, 'e' | 'i') => ("", 1),
            'c' if next == 'h' => ("k", 2),
            'g' if next == 'h' => ("g", 2),
            'c' if next == 'i' && is_vowel(after) => ("tʃ", 2),
            'g' if next == 'i' && is_vowel(after) => ("dʒ", 2),
            'c' if soft => ("tʃ", 1),
            'g' if next == 'n' => ("ɲ", 2),
            // gli + vowel ("figlio") and a final gli ("gli")
            'g' if next == 'l' && after == 'i' && is_vowel(at(i + 3)) => ("ʎ", 3),
            'g' if next == 'l' && after == 'i' => ("ʎi", 3),
            'g' if soft => ("dʒ", 1),
            'q' if next == 'u' => ("kw", 2),
            'c' | 'k' | 'q' => ("k", 1),
            'h' => ("", 1),
            'z' => ("ts", 1),
            'x' => ("ks", 1),
            'y' => ("i", 1),
            'j' => ("i", 1),
            'w' => ("u", 1),
            _ => {
                out.push(c.to_string());
                i += 1;
                continue;
            }
        };
        out.push(sound.to_string());
        i += step;
    }
    // doubled sounds count once ("tt" → t); length isn't scored
    let mut sounds: Vec<char> = Vec::new();
    for s in out {
        for ch in s.chars().filter_map(coarse) {
            if sounds.last() != Some(&ch) || is_vowel(ch) {
                sounds.push(ch);
            }
        }
    }
    sounds
}

/// The target text as words with their sounds. Apostrophes join a word to
/// the next ("l'acqua" sounds like one word).
pub fn target_sounds(text: &str) -> Vec<WordSounds> {
    let mut words = Vec::new();
    for raw in text.split_whitespace() {
        // keep letters and apostrophes; "l'acqua" stays one word on screen
        let word: String = raw.chars().filter(|c| c.is_alphabetic() || *c == '\'' || *c == '’').collect();
        if word.chars().any(char::is_alphabetic) {
            let sounds = italian_sounds(&word);
            if !sounds.is_empty() {
                words.push(WordSounds { word: raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’').to_string(), sounds });
            }
        }
    }
    words
}

/// One sound in a small shared alphabet, so the model's symbols and ours
/// compare fairly: open and closed e/o are the same, s and z are the same,
/// r in any form is r, glides are i and u. Stress, length and other marks
/// are dropped (None).
pub fn coarse(c: char) -> Option<char> {
    Some(match c {
        'a' | 'ɑ' | 'æ' | 'ɐ' | 'ä' => 'a',
        'e' | 'ɛ' | 'ə' | 'ɜ' | 'ɘ' | 'œ' | 'ø' => 'e',
        'i' | 'ɪ' | 'j' | 'y' | 'ɨ' => 'i',
        'o' | 'ɔ' | 'ɒ' | 'ɵ' => 'o',
        'u' | 'ʊ' | 'w' | 'ɯ' | 'ʉ' => 'u',
        'p' => 'p',
        'b' | 'β' => 'b',
        't' | 'ʈ' => 't',
        'd' | 'ɖ' | 'ð' => 'd',
        'k' | 'q' | 'c' => 'k',
        'g' | 'ɡ' | 'ɣ' => 'g',
        'f' | 'ɸ' => 'f',
        'v' | 'ʋ' => 'v',
        's' | 'z' => 's',
        'ʃ' | 'ʒ' | 'ɕ' | 'ʑ' => 'ʃ',
        'm' | 'ɱ' => 'm',
        'n' | 'ŋ' => 'n',
        'ɲ' => 'ɲ',
        'l' | 'ɫ' => 'l',
        'ʎ' => 'ʎ',
        'r' | 'ɾ' | 'ɹ' | 'ʁ' | 'ʀ' | 'ɽ' => 'r',
        'x' | 'χ' | 'h' | 'ɦ' => 'h',
        _ => return None,
    })
}

/// The model's tokens ("tʃ", "aː", "ˈe") as coarse sounds, one char each.
pub fn heard_sounds(tokens: &[String]) -> Vec<char> {
    tokens.iter().flat_map(|t| t.chars().filter_map(coarse).collect::<Vec<_>>()).collect()
}

// ---------- lining up and colouring ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Green,
    Yellow,
    Red,
}

impl Verdict {
    fn from_score(score: f32, green: f32, yellow: f32) -> Self {
        if score >= green {
            Verdict::Green
        } else if score >= yellow {
            Verdict::Yellow
        } else {
            Verdict::Red
        }
    }

    /// The result to record for the speaking track.
    pub fn result(self) -> &'static str {
        match self {
            Verdict::Green => "green",
            Verdict::Yellow => "yellow",
            Verdict::Red => "red",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct WordScore {
    pub word: String,
    /// 0.0 to 1.0: how well the word's sounds came out
    pub score: f32,
    pub verdict: Verdict,
    /// the sounds it should have, and what was heard, in the shared alphabet
    /// (for "expected s-t-a-i, heard t-u")
    pub expected: String,
    pub heard: String,
    /// when the word was said, in seconds (None if nothing of it was heard)
    pub span: Option<(f32, f32)>,
}

/// One expected sound and how it came out.
#[derive(Clone, PartialEq, Debug)]
pub struct SoundMark {
    pub expected: char,
    /// what was heard in its place (None: nothing)
    pub heard: Option<char>,
    pub verdict: Verdict,
    /// when, in seconds (guessed from its neighbours if it wasn't heard)
    pub start: f32,
    pub end: f32,
    /// which word it belongs to
    pub word: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub struct SpeakScore {
    pub words: Vec<WordScore>,
    /// 0.0 to 1.0
    pub score: f32,
    pub verdict: Verdict,
    /// the big number: 0 to 100
    pub accuracy: u8,
    pub sounds: Vec<SoundMark>,
}

/// A heard sound in the shared alphabet, with its time and certainty.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Heard {
    pub sound: char,
    pub start: f32,
    pub end: f32,
    /// 0.0 to 1.0
    pub prob: f32,
}

/// A word is green at this share of its sounds right, yellow at this.
pub const WORD_GREEN: f32 = 0.75;
pub const WORD_YELLOW: f32 = 0.5;
/// The whole sentence is green at this share, yellow at this.
pub const SENTENCE_GREEN: f32 = 0.8;
pub const SENTENCE_YELLOW: f32 = 0.6;
/// A right sound the model was less sure of than this counts as unclear (yellow).
/// The small int8 model is rarely very sure, so this is low.
pub const CLEAR_SOUND: f32 = 0.3;
/// An extra sound in the middle of the recording costs this much (noise and
/// breaths before the first word or after the last cost nothing).
pub const EXTRA_SOUND_COST: f32 = 0.25;

/// Sounds a learner, a phone mic or the model mix up easily: close vowels,
/// voiced and voiceless pairs, l/r and their soft forms. Saying one for the
/// other is "almost" (yellow), not wrong.
pub fn near(a: char, b: char) -> bool {
    const PAIRS: [(char, char); 13] = [
        ('e', 'i'),
        ('o', 'u'),
        ('a', 'e'),
        ('a', 'o'),
        ('t', 'd'),
        ('p', 'b'),
        ('k', 'g'),
        ('f', 'v'),
        ('s', 'ʃ'),
        ('n', 'm'),
        ('n', 'ɲ'),
        ('l', 'ʎ'),
        ('l', 'r'),
    ];
    PAIRS.iter().any(|&(x, y)| (a == x && b == y) || (a == y && b == x))
}

/// The model's timed sounds in the shared alphabet: a token like "tʃ" becomes
/// two sounds sharing its time.
pub fn heard_timed(tokens: &[(String, f32, f32, f32)]) -> Vec<Heard> {
    let mut out: Vec<Heard> = Vec::new();
    for (token, start, end, prob) in tokens {
        let chars: Vec<char> = token.chars().filter_map(coarse).collect();
        let step = (end - start) / chars.len().max(1) as f32;
        for (k, c) in chars.into_iter().enumerate() {
            let h = Heard { sound: c, start: start + step * k as f32, end: start + step * (k + 1) as f32, prob: *prob };
            // a doubled consonant ("tt" in "gatto") heard as two: one sound,
            // since the target counts it once too
            match out.last_mut() {
                Some(last) if last.sound == c && !is_vowel(c) => {
                    last.end = h.end;
                    last.prob = last.prob.max(h.prob);
                }
                _ => out.push(h),
            }
        }
    }
    out
}

/// Score without timing (every sound heard clearly at time 0): for tests and
/// for anything that only has the sound list.
pub fn score(target: &[WordSounds], heard: &[char]) -> SpeakScore {
    let timed: Vec<Heard> = heard.iter().map(|c| Heard { sound: *c, start: 0.0, end: 0.0, prob: 1.0 }).collect();
    score_timed(target, &timed)
}

/// Line up what should be said with what was heard (edit distance), mark
/// every expected sound green (right and clear), yellow (right but unclear)
/// or red (wrong or missing), and score each word and the whole.
pub fn score_timed(target: &[WordSounds], heard: &[Heard]) -> SpeakScore {
    let expected: Vec<(char, usize)> = target
        .iter()
        .enumerate()
        .flat_map(|(w, ws)| ws.sounds.iter().map(move |c| (*c, w)))
        .collect();
    let (n, m) = (expected.len(), heard.len());
    // cost of saying `b` for `a`: right 0, close 0.5, wrong 1
    let cost = |a: char, b: char| if a == b { 0.0 } else if near(a, b) { 0.5 } else { 1.0 };
    let mut d = vec![vec![0.0f32; m + 1]; n + 1];
    for i in 0..=n {
        d[i][0] = i as f32;
    }
    for j in 0..=m {
        d[0][j] = j as f32;
    }
    for i in 1..=n {
        for j in 1..=m {
            let sub = d[i - 1][j - 1] + cost(expected[i - 1].0, heard[j - 1].sound);
            d[i][j] = sub.min(d[i - 1][j] + 1.0).min(d[i][j - 1] + 1.0);
        }
    }
    // walk back: what each expected sound lined up with
    let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
    let mut paired: Vec<Option<usize>> = vec![None; n];
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        if close(d[i][j], d[i - 1][j - 1] + cost(expected[i - 1].0, heard[j - 1].sound)) {
            paired[i - 1] = Some(j - 1);
            i -= 1;
            j -= 1;
        } else if close(d[i][j], d[i - 1][j] + 1.0) {
            i -= 1;
        } else {
            j -= 1;
        }
    }

    let mut sounds: Vec<SoundMark> = expected
        .iter()
        .zip(&paired)
        .map(|((c, w), p)| match p.map(|j| heard[j]) {
            Some(h) if h.sound == *c => SoundMark {
                expected: *c,
                heard: Some(h.sound),
                verdict: if h.prob >= CLEAR_SOUND { Verdict::Green } else { Verdict::Yellow },
                start: h.start,
                end: h.end,
                word: *w,
            },
            Some(h) if near(*c, h.sound) => SoundMark {
                expected: *c,
                heard: Some(h.sound),
                verdict: Verdict::Yellow,
                start: h.start,
                end: h.end,
                word: *w,
            },
            Some(h) => SoundMark { expected: *c, heard: Some(h.sound), verdict: Verdict::Red, start: h.start, end: h.end, word: *w },
            None => SoundMark { expected: *c, heard: None, verdict: Verdict::Red, start: -1.0, end: -1.0, word: *w },
        })
        .collect();
    // a missing sound sits between its neighbours in time
    for k in 0..sounds.len() {
        if sounds[k].start < 0.0 {
            let before = sounds[..k].iter().rev().find(|s| s.start >= 0.0).map(|s| s.end);
            let after = sounds[k + 1..].iter().find(|s| s.start >= 0.0).map(|s| s.start);
            let at = match (before, after) {
                (Some(b), Some(a)) => (a + b) / 2.0,
                (Some(b), None) => b,
                (None, Some(a)) => a,
                (None, None) => 0.0,
            };
            sounds[k].start = at;
            sounds[k].end = at;
        }
    }

    let value = |v: Verdict| match v {
        Verdict::Green => 1.0,
        Verdict::Yellow => 0.6,
        Verdict::Red => 0.0,
    };
    let words: Vec<WordScore> = target
        .iter()
        .enumerate()
        .map(|(w, ws)| {
            let mine: Vec<&SoundMark> = sounds.iter().filter(|s| s.word == w).collect();
            let s = mine.iter().map(|m| value(m.verdict)).sum::<f32>() / mine.len().max(1) as f32;
            let heard_marks: Vec<&&SoundMark> = mine.iter().filter(|m| m.heard.is_some()).collect();
            let span = if heard_marks.is_empty() || mine.iter().all(|m| m.end <= 0.0) {
                None
            } else {
                let a = mine.iter().map(|m| m.start).fold(f32::MAX, f32::min);
                let b = mine.iter().map(|m| m.end).fold(0.0, f32::max);
                Some((a, b))
            };
            WordScore {
                word: ws.word.clone(),
                score: s,
                verdict: Verdict::from_score(s, WORD_GREEN, WORD_YELLOW),
                expected: mine.iter().map(|m| m.expected.to_string()).collect::<Vec<_>>().join("-"),
                heard: mine.iter().filter_map(|m| m.heard).map(|c| c.to_string()).collect::<Vec<_>>().join("-"),
                span,
            }
        })
        .collect();
    // the whole: sound values, less a little for each extra sound in the
    // middle (noise before the first word or after the last is free)
    let used: Vec<usize> = paired.iter().flatten().copied().collect();
    let extra = match (used.iter().min(), used.iter().max()) {
        (Some(&first), Some(&last)) => (last - first + 1).saturating_sub(used.len()) as f32,
        _ => 0.0,
    };
    let overall = if n == 0 {
        0.0
    } else {
        ((sounds.iter().map(|s| value(s.verdict)).sum::<f32>() - extra * EXTRA_SOUND_COST) / n as f32).clamp(0.0, 1.0)
    };
    SpeakScore {
        words,
        score: overall,
        verdict: Verdict::from_score(overall, SENTENCE_GREEN, SENTENCE_YELLOW),
        accuracy: (overall * 100.0).round() as u8,
        sounds,
    }
}

// ---------- hearing when you've finished ----------

/// Watches the mic level (one reading every `STEP_MS`) and says when the
/// learner has finished talking: some speech, then about a second of quiet.
/// The first few readings set the room's noise level, and it keeps the
/// quietest level it sees, so a noisy room or emulator still works.
#[derive(Clone, Debug)]
pub struct SpeechEnd {
    floor: f32,
    readings: u32,
    speaking_ms: u32,
    quiet_ms: u32,
    total_ms: u32,
}

impl SpeechEnd {
    /// How often the level is read.
    pub const STEP_MS: u32 = 80;
    /// Quiet after speech that ends the recording.
    pub const END_QUIET_MS: u32 = 1000;
    /// Speech needed before quiet can end it (a cough isn't a sentence).
    pub const MIN_SPEECH_MS: u32 = 240;
    /// Stop anyway after this long.
    pub const MAX_MS: u32 = 12_000;

    pub fn new() -> Self {
        Self { floor: 1.0, readings: 0, speaking_ms: 0, quiet_ms: 0, total_ms: 0 }
    }

    /// Has the learner been speaking yet?
    pub fn heard_speech(&self) -> bool {
        self.speaking_ms >= Self::MIN_SPEECH_MS
    }

    /// Add one level reading (0.0 to 1.0). True when it's time to stop.
    pub fn push(&mut self, level: f32) -> bool {
        self.total_ms += Self::STEP_MS;
        self.floor = self.floor.min(level);
        self.readings += 1;
        if self.readings <= 3 {
            return false;
        }
        let loud = level > (self.floor * 2.5).max(0.08);
        if loud {
            self.speaking_ms += Self::STEP_MS;
            self.quiet_ms = 0;
        } else if self.heard_speech() {
            self.quiet_ms += Self::STEP_MS;
        }
        (self.heard_speech() && self.quiet_ms >= Self::END_QUIET_MS) || self.total_ms >= Self::MAX_MS
    }
}

impl Default for SpeechEnd {
    fn default() -> Self {
        Self::new()
    }
}

/// Loudness bars for a recording: `count` bars from 0.0 to 1.0.
pub fn loudness_bars(audio: &[f32], count: usize) -> Vec<f32> {
    if audio.is_empty() || count == 0 {
        return vec![0.0; count];
    }
    let chunk = (audio.len() / count).max(1);
    let rms: Vec<f32> = audio
        .chunks(chunk)
        .take(count)
        .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt())
        .collect();
    let peak = rms.iter().cloned().fold(1e-6, f32::max);
    rms.iter().map(|r| (r / peak).clamp(0.0, 1.0)).collect()
}

/// The verdict for a moment of the recording (seconds): the sound said then,
/// or None in a pause.
pub fn verdict_at(result: &SpeakScore, t: f32) -> Option<Verdict> {
    const SLACK: f32 = 0.04;
    result.sounds.iter().find(|s| t >= s.start - SLACK && t <= s.end + SLACK).map(|s| s.verdict)
}

// ---------- what to say: everything in the app, repeated until it sticks ----------

/// Something to read aloud, and the familiar words it gives spoken greens to.
#[derive(Clone, PartialEq, Debug)]
pub struct SpeakItem {
    pub text: String,
    /// the phrase's own term, if it's a phrase or idiom
    pub phrase_id: Option<String>,
    /// familiar words in it that still need greens (they're credited on green)
    pub term_ids: Vec<String>,
    /// "review" (said before, due again), "phrase", "book", or "teaser"
    /// (a phrase you haven't unlocked yet: practise it anyway)
    pub source: &'static str,
    /// greens this exact text has had so far
    pub greens: u32,
}

/// Familiar words that still need spoken greens for mastery, with their
/// lower-case forms.
fn needy_words(conn: &Connection, greens_needed: i64) -> Result<Vec<(String, String)>> {
    conn.prepare(
        "SELECT t.id, lower(t.text) FROM term_progress p JOIN terms t ON t.id = p.term_id
         WHERE t.type = 'word' AND p.status = 'familiar' AND p.speaking_greens < ?1
         ORDER BY p.speaking_greens, p.understanding_points DESC",
    )?
    .query_map(params![greens_needed], |r| Ok((r.get(0)?, r.get(1)?)))?
    .collect()
}

/// A text is retired from speaking practice after this many greens.
pub const GREENS_TO_RETIRE: u32 = 3;
/// After a green, a text comes back after these many minutes (1st, 2nd green):
/// spaced repetition, so it's said again just as it starts to fade.
pub const REVIEW_MINUTES: [f64; 2] = [10.0, 24.0 * 60.0];

/// What you've said before: text → (greens, minutes since last try, last verdict).
fn history(conn: &Connection) -> Result<std::collections::HashMap<String, (u32, f64, String)>> {
    conn.prepare(
        "SELECT p.sentence_text,
                SUM(p.verdict = 'green'),
                (julianday('now') - julianday(MAX(p.at))) * 24 * 60,
                (SELECT q.verdict FROM pronunciation_attempts q WHERE q.sentence_text = p.sentence_text ORDER BY q.at DESC, q.id DESC LIMIT 1)
         FROM pronunciation_attempts p GROUP BY p.sentence_text",
    )?
    .query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, i64>(1)? as u32, r.get::<_, f64>(2)?, r.get::<_, String>(3)?))))?
    .collect()
}

/// Is a text due? Never said: yes. Not green last time: yes. Green: after its
/// review gap. Retired after `GREENS_TO_RETIRE` greens.
fn due(greens: u32, minutes_ago: f64, last: &str) -> bool {
    if greens >= GREENS_TO_RETIRE {
        return false;
    }
    if last != "green" || greens == 0 {
        return true;
    }
    minutes_ago >= REVIEW_MINUTES[(greens as usize - 1).min(REVIEW_MINUTES.len() - 1)]
}

/// Up to `count` things to say. Reviews that are due come first (the same
/// texts again, so they stick), then new ones: phrases and idioms (the word
/// list and any phrase pack you own), sentences from your books (generated
/// and imported), and one teaser phrase you haven't unlocked yet.
/// The longest text Speaking asks for, in seconds at a learner's pace. The
/// recording stops at `SpeechEnd::MAX_MS` (12 s), so this leaves room to
/// spare and nothing gets cut off.
pub const MAX_SAY_SECONDS: f32 = 7.0;
/// A careful learner's pace: syllables a second.
pub const LEARNER_SYLLABLES_PER_SECOND: f32 = 2.5;

/// About how long a learner takes to say `text`: its syllables (each run of
/// vowels in a word) at a learner's pace, plus a moment to start.
pub fn speaking_seconds(text: &str) -> f32 {
    let syllables: usize = target_sounds(text)
        .iter()
        .map(|w| {
            let mut runs = 0;
            let mut in_vowel = false;
            for c in &w.sounds {
                let v = is_vowel(*c);
                if v && !in_vowel {
                    runs += 1;
                }
                in_vowel = v;
            }
            runs.max(1)
        })
        .sum();
    syllables as f32 / LEARNER_SYLLABLES_PER_SECOND + 0.5
}

/// Below this many familiar words, Speaking keeps to short, simple texts.
pub const BEGINNER_WORDS: usize = 50;
/// The longest new text for a beginner, in seconds ("Sto bene, grazie.").
pub const BEGINNER_SAY_SECONDS: f32 = 3.0;

/// The longest new story sentence for a beginner, in seconds.
pub const BEGINNER_STORY_SECONDS: f32 = 5.0;

/// Short enough to say in one go without being cut off.
pub fn fits_one_take(text: &str) -> bool {
    speaking_seconds(text) <= MAX_SAY_SECONDS
}

pub fn speak_items(conn: &Connection, root: &Path, count: usize, greens_needed: i64) -> Result<Vec<SpeakItem>> {
    let known: HashSet<String> = conn
        .prepare("SELECT term_id FROM term_progress WHERE status IN ('familiar', 'mastered')")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;
    let needy = needy_words(conn, greens_needed)?;
    let needy_ids: HashSet<&str> = needy.iter().map(|(id, _)| id.as_str()).collect();
    let said = history(conn)?;
    let mut candidates: Vec<SpeakItem> = Vec::new();
    let mut teasers: Vec<SpeakItem> = Vec::new();
    // phrases with no verb ("Grazie mille!", "Per favore."): not full
    // sentences, so at most one a round, after the sentences
    let mut fragments: HashSet<String> = HashSet::new();

    // phrases and idioms
    let phrases: Vec<(String, String, Option<String>)> = conn
        .prepare("SELECT id, text, level FROM terms WHERE type IN ('phrase', 'idiom') ORDER BY COALESCE(frequency_rank, 999999), id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_>>()?;
    for (id, text, level) in phrases {
        // a phrase ending in "…" is a frame to fill in ("Mi chiamo…"): not a whole thing to say
        if text.trim_end().ends_with('…') {
            continue;
        }
        let parts: Vec<String> = conn
            .prepare("SELECT word_term_id FROM term_components WHERE phrase_term_id = ?1 ORDER BY position")?
            .query_map(params![id], |r| r.get(0))?
            .collect::<Result<_>>()?;
        let text = text.trim_end_matches('…').trim().to_string();
        let has_verb: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM term_components tc JOIN terms t ON t.id = tc.word_term_id
                 WHERE tc.phrase_term_id = ?1 AND t.part_of_speech = 'verb'",
                params![id],
                |r| r.get(0),
            )
            .unwrap_or(false);
        if !has_verb {
            fragments.insert(text.clone());
        }
        let term_ids: Vec<String> = parts.iter().filter(|p| needy_ids.contains(p.as_str())).cloned().collect();
        let item = |source| SpeakItem { text: text.clone(), phrase_id: Some(id.clone()), term_ids: term_ids.clone(), source, greens: 0 };
        // bought in a phrase pack: yours to practise right away
        let bought: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM term_sources WHERE term_id = ?1 AND source_type = 'phrase_pack'",
                params![id],
                |r| r.get(0),
            )
            .unwrap_or(false);
        // the everyday A1 phrases ("Come stai?", "Grazie mille!") are open
        // from day one, so there's something to say right away
        let everyday = level.as_deref() == Some("A1");
        if everyday || bought || parts.iter().any(|p| known.contains(p)) || known.contains(&id) {
            candidates.push(item("phrase"));
        } else {
            teasers.push(item("teaser"));
        }
    }

    // sentences from books and stories you've opened (you've read them, now
    // say them), the most recent first
    let chapters: Vec<String> = conn
        .prepare(
            "SELECT c.id FROM chapters c JOIN books b ON b.id = c.book_id
             WHERE b.last_opened_at IS NOT NULL
             ORDER BY b.last_opened_at DESC, c.number LIMIT 30",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;
    for chapter in chapters {
        let Some(text) = crate::library::chapter_text(conn, root, &chapter) else { continue };
        for sentence in text.split_inclusive(['.', '!', '?']) {
            let sentence = sentence.trim().trim_start_matches('#').trim();
            // whole sentences only (the last piece of a chapter may not end
            // in . ! or ?), at least 3 words, and short enough for one take
            let whole = sentence.ends_with(['.', '!', '?']);
            if !whole || sentence.split_whitespace().count() < 3 || !fits_one_take(sentence) {
                continue;
            }
            let tokens: HashSet<String> = crate::library::tokenize(&sentence.to_lowercase()).into_iter().map(|t| t.word).collect();
            let term_ids: Vec<String> = needy.iter().filter(|(_, w)| tokens.contains(w)).map(|(id, _)| id.clone()).collect();
            if !candidates.iter().any(|c| c.text == sentence) {
                candidates.push(SpeakItem { text: sentence.to_string(), phrase_id: None, term_ids, source: "book", greens: 0 });
            }
        }
    }

    // reviews: said before and due again, fewest greens first
    let mut reviews: Vec<SpeakItem> = Vec::new();
    let mut fresh: Vec<SpeakItem> = Vec::new();
    // nothing longer than one take, phrases and old reviews included
    candidates.retain(|i| fits_one_take(&i.text));
    teasers.retain(|i| fits_one_take(&i.text));
    for mut item in candidates.into_iter().chain(teasers.iter().cloned()) {
        match said.get(&item.text) {
            Some((greens, ago, last)) => {
                if due(*greens, *ago, last) {
                    item.greens = *greens;
                    item.source = "review";
                    reviews.push(item);
                }
            }
            None if item.source != "teaser" => fresh.push(item),
            None => {}
        }
    }
    reviews.sort_by_key(|i| i.greens);
    // new texts: simple first. While you know few words, short ones only
    // (under about 3 seconds); then the ones that help a word toward mastery
    // first, shorter before longer
    let beginner = known.len() < BEGINNER_WORDS;
    if beginner {
        // story sentences you've read can be a little longer
        fresh.retain(|i| {
            let limit = if i.source == "book" { BEGINNER_STORY_SECONDS } else { BEGINNER_SAY_SECONDS };
            speaking_seconds(&i.text) <= limit
        });
    }
    let tenths = |i: &SpeakItem| (speaking_seconds(&i.text) * 10.0) as i64;
    if beginner {
        fresh.sort_by_key(|i| (tenths(i), std::cmp::Reverse(i.term_ids.len())));
    } else {
        fresh.sort_by_key(|i| (std::cmp::Reverse(i.term_ids.len()), tenths(i)));
    }
    // full sentences first; one verbless phrase at most, at the end
    let (sentences, mut short_bits): (Vec<SpeakItem>, Vec<SpeakItem>) =
        fresh.into_iter().partition(|i| !fragments.contains(&i.text));
    short_bits.truncate(1);
    // take turns: a phrase, then a sentence from your stories, so every round
    // has some of both
    let (stories, phrases): (Vec<SpeakItem>, Vec<SpeakItem>) = sentences.into_iter().partition(|i| i.source == "book");
    let mut stories = stories.into_iter();
    let mut mixed: Vec<SpeakItem> = Vec::new();
    for p in phrases {
        mixed.push(p);
        if let Some(st) = stories.next() {
            mixed.push(st);
        }
    }
    mixed.extend(stories);
    let fresh: Vec<SpeakItem> = mixed.into_iter().chain(short_bits).collect();

    // a round: reviews first (up to most of it), then new, then one teaser
    let mut round: Vec<SpeakItem> = reviews.into_iter().take(count.saturating_sub(2).max(1)).collect();
    let mut fresh = fresh.into_iter();
    while round.len() + 1 < count {
        match fresh.next() {
            Some(item) => round.push(item),
            None => break,
        }
    }
    if let Some(teaser) = teasers.into_iter().find(|t| !said.contains_key(&t.text) && !fragments.contains(&t.text)) {
        round.push(teaser);
    } else if let Some(item) = fresh.next() {
        round.push(item);
    }
    round.truncate(count);
    Ok(round)
}

/// Save one try (pronunciation_attempts) and return its id. Recording the
/// spoken greens for the words is `progress::record_answer`'s job.
pub fn save_attempt(tx: &rusqlite::Transaction, item: &SpeakItem, result: &SpeakScore) -> Result<i64> {
    let words: Vec<serde_json::Value> = result
        .words
        .iter()
        .map(|w| serde_json::json!({ "text": w.word, "score": w.score, "verdict": w.verdict.result() }))
        .collect();
    tx.execute(
        "INSERT INTO pronunciation_attempts (sentence_text, overall_score, verdict, word_scores_json, at)
         VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))",
        params![item.text, result.score as f64, result.verdict.result(), serde_json::to_string(&words).unwrap_or_default()],
    )?;
    Ok(tx.last_insert_rowid())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(word: &str) -> String {
        italian_sounds(word).into_iter().collect()
    }

    #[test]
    fn italian_spelling_becomes_sounds() {
        assert_eq!(s("ciao"), "tʃao");
        assert_eq!(s("chiave"), "kiave");
        assert_eq!(s("gelato"), "dʃelato"); // ʒ and ʃ share one sound here
        assert_eq!(s("giorno"), "dʃorno");
        assert_eq!(s("ghiaccio"), "giatʃo");
        assert_eq!(s("scena"), "ʃena");
        assert_eq!(s("sciarpa"), "ʃarpa");
        assert_eq!(s("gnocchi"), "ɲoki");
        assert_eq!(s("figlio"), "fiʎo");
        assert_eq!(s("gli"), "ʎi");
        assert_eq!(s("acqua"), "akua");
        assert_eq!(s("hotel"), "otel");
        assert_eq!(s("pizza"), "pitsa");
        assert_eq!(s("perché"), "perke");
        assert_eq!(s("questo"), "kuesto");
        assert_eq!(s("oggi"), "odʃi");
    }

    #[test]
    fn model_symbols_become_the_same_sounds() {
        let tokens: Vec<String> = ["tʃ", "aː", "ˈo"].iter().map(|t| t.to_string()).collect();
        assert_eq!(heard_sounds(&tokens).into_iter().collect::<String>(), "tʃao");
        let tokens: Vec<String> = ["ɡ", "r", "a", "t", "s", "j", "ɛ"].iter().map(|t| t.to_string()).collect();
        let target = target_sounds("Grazie!");
        assert_eq!(score(&target, &heard_sounds(&tokens)).verdict, Verdict::Green);
    }

    #[test]
    fn a_wrong_word_turns_red_and_the_rest_stays_green() {
        let target = target_sounds("Come stai?");
        // "come" right, "stai" said as "tu"
        let heard: Vec<char> = "kometu".chars().collect();
        let result = score(&target, &heard);
        assert_eq!(result.words[0].verdict, Verdict::Green);
        assert_eq!(result.words[1].verdict, Verdict::Red);
        assert_ne!(result.verdict, Verdict::Green);
        // all of it right
        let heard: Vec<char> = "komestai".chars().collect();
        assert_eq!(score(&target, &heard).verdict, Verdict::Green);
        // nothing heard
        assert_eq!(score(&target, &[]).verdict, Verdict::Red);
    }

    #[test]
    fn unclear_sounds_are_yellow_and_have_a_time() {
        let target = target_sounds("ciao");
        // tʃ a o, the "o" mumbled
        let heard = heard_timed(&[
            ("tʃ".into(), 0.0, 0.2, 0.9),
            ("a".into(), 0.2, 0.4, 0.9),
            ("o".into(), 0.4, 0.6, 0.2),
        ]);
        let r = score_timed(&target, &heard);
        assert_eq!(r.sounds.last().unwrap().verdict, Verdict::Yellow);
        assert_eq!(verdict_at(&r, 0.1), Some(Verdict::Green));
        assert_eq!(verdict_at(&r, 0.5), Some(Verdict::Yellow));
        assert_eq!(verdict_at(&r, 2.0), None);
        assert!(r.accuracy > 80 && r.accuracy < 100, "{}", r.accuracy);
        assert_eq!(r.words[0].expected, "t-ʃ-a-o");
    }

    #[test]
    fn loudness_bars_are_scaled_to_the_loudest() {
        let audio: Vec<f32> = (0..1600).map(|i| if i < 800 { 0.01 } else { 0.5 }).collect();
        let b = loudness_bars(&audio, 4);
        assert_eq!(b.len(), 4);
        assert!(b[0] < 0.1 && (b[3] - 1.0).abs() < 1e-3);
    }

    #[test]
    fn texts_come_back_on_a_schedule_until_they_stick() {
        assert!(due(0, 0.0, "red"));
        assert!(due(1, 0.0, "yellow")); // not green last time: again soon
        assert!(!due(1, 5.0, "green")); // green: wait 10 minutes
        assert!(due(1, 11.0, "green"));
        assert!(!due(2, 60.0, "green")); // second green: wait a day
        assert!(due(2, 25.0 * 60.0, "green"));
        assert!(!due(3, 1e6, "green")); // three greens: it stuck
    }

    #[test]
    fn words_keep_their_written_form() {
        let t = target_sounds("Sto bene, grazie.");
        let words: Vec<&str> = t.iter().map(|w| w.word.as_str()).collect();
        assert_eq!(words, ["Sto", "bene", "grazie"]);
        assert_eq!(target_sounds("l'acqua")[0].word, "l'acqua");
    }

    #[test]
    fn close_sounds_are_almost_and_noise_at_the_edges_is_free() {
        let target = target_sounds("gatto");
        // g a t t o, said "gado" with breath before and after
        let tokens: Vec<(String, f32, f32, f32)> = ["h", "g", "a", "d", "o", "h"]
            .iter()
            .enumerate()
            .map(|(k, t)| (t.to_string(), k as f32 * 0.1, k as f32 * 0.1 + 0.1, 0.9))
            .collect();
        let r = score_timed(&target, &heard_timed(&tokens));
        assert_eq!(r.sounds[2].verdict, Verdict::Yellow, "t heard as d is close");
        assert!(r.accuracy >= 85, "{}", r.accuracy);
        // the doubled t heard twice is still one sound
        let twice: Vec<(String, f32, f32, f32)> = ["g", "a", "t", "t", "o"]
            .iter()
            .enumerate()
            .map(|(k, t)| (t.to_string(), k as f32 * 0.1, k as f32 * 0.1 + 0.1, 0.9))
            .collect();
        assert_eq!(score_timed(&target, &heard_timed(&twice)).accuracy, 100);
    }

    #[test]
    fn it_stops_after_you_finish_talking() {
        let mut end = SpeechEnd::new();
        // room noise, then speech, then quiet
        let mut levels = vec![0.03; 5];
        levels.extend(vec![0.4; 10]);
        levels.extend(vec![0.03; 20]);
        let stop_at = levels.iter().position(|l| end.push(*l)).expect("should stop");
        let quiet_steps = SpeechEnd::END_QUIET_MS.div_ceil(SpeechEnd::STEP_MS) as usize;
        assert_eq!(stop_at, 15 + quiet_steps - 1);
        // silence alone never ends it early
        let mut end = SpeechEnd::new();
        assert!(!(0..50).any(|_| end.push(0.03)));
    }

    #[test]
    fn texts_fit_in_one_take() {
        assert!(fits_one_take("Il gatto dorme sul divano."));
        assert!(fits_one_take("Vorrei un caffè, per favore."));
        let long = "La mattina presto mia sorella prende sempre il treno per andare a lavorare in città con le sue amiche.";
        assert!(!fits_one_take(long), "{}", speaking_seconds(long));
        // the limit leaves room before the recording's own 12-second stop
        assert!(MAX_SAY_SECONDS * 1000.0 < SpeechEnd::MAX_MS as f32);
        // the starter phrases are beginner-sized
        for p in ["Come stai?", "Sto bene, grazie.", "Grazie mille!", "Non c'è problema."] {
            assert!(speaking_seconds(p) <= BEGINNER_SAY_SECONDS, "{p}: {}", speaking_seconds(p));
        }
    }
}
