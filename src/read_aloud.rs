// src/read_aloud.rs
//! Reading a chapter aloud, and coins for reading.
//!
//! `ReadAloud` goes through a chapter one sentence at a time: say it, it
//! stops by itself when you finish, and you see your score and each word
//! coloured, like Speaking. Every try is saved like a Speaking try, so the
//! sentences come back in Speaking on their review schedule.
//!
//! Coins (economy.json `readingRewards`) come only from reading aloud, so
//! they can't be earned by tapping through. Each sentence that reaches your
//! level's accuracy pays, and the chapter pays a bonus when enough of its
//! sentences passed; a book pays this way for its first two read-throughs
//! (`paidReads`), then it's practice only. Amounts are random within a range, with a small
//! chance of a lucky ×3, so it never feels like a fixed wage. Higher levels
//! pay more but need better accuracy (A1 75%, A2 80%, B1 85%, B2+ 90%).
//! Opening, finishing or listening to a chapter pays nothing.
//!
//! Payouts are announced on the bus (`events::AppEvent::CoinsEarned`): the
//! coin card listens (coin_burst.rs).

use std::sync::OnceLock;

use dioxus::prelude::*;
use icons::{ArrowRight, Coins, Mic, Square, Volume2, X};
use rusqlite::{params, Result, Transaction};
use serde_json::Value;

use crate::audio::{Recorder, TARGET_RATE};
use crate::components::*;
use crate::models::{use_model, use_model_manager, ModelStatus};
use crate::speaking::{self, SpeakItem, SpeakScore, SpeechEnd, Verdict};
use crate::state::ModelKind;
use crate::{speech, store};

const ECONOMY_JSON: &str = include_str!("./data/economy.json");

fn economy() -> &'static Value {
    static E: OnceLock<Value> = OnceLock::new();
    E.get_or_init(|| serde_json::from_str(ECONOMY_JSON).unwrap_or(Value::Null))
}

/// How one level pays for reading aloud (economy.json `readingRewards.byLevel`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LevelRule {
    /// accuracy (%) a sentence needs to earn coins
    pub pass_accuracy: u8,
    /// coins for a sentence that passes: somewhere in this range
    pub sentence: (u32, u32),
    /// share of the chapter's sentences that must pass for the chapter bonus
    pub chapter_share: f32,
    /// the chapter bonus: somewhere in this range
    pub chapter: (u32, u32),
}

/// The rule for a level. C1 and C2 use B2's; missing numbers use these defaults.
pub fn level_rule(level: &str) -> LevelRule {
    let (pass, s_lo, s_hi, share, c_lo, c_hi) = match level {
        "A1" => (75.0, 2.0, 6.0, 0.5, 20.0, 40.0),
        "A2" => (80.0, 4.0, 10.0, 0.6, 40.0, 80.0),
        "B1" => (85.0, 8.0, 16.0, 0.7, 80.0, 140.0),
        _ => (90.0, 12.0, 24.0, 0.8, 120.0, 200.0),
    };
    let key = match level {
        "A1" | "A2" | "B1" => level,
        _ => "B2",
    };
    let r = &economy()["readingRewards"]["byLevel"][key];
    let n = |v: &Value, d: f64| v.as_f64().unwrap_or(d);
    LevelRule {
        pass_accuracy: n(&r["passAccuracy"], pass) as u8,
        sentence: (n(&r["sentenceMin"], s_lo) as u32, n(&r["sentenceMax"], s_hi) as u32),
        chapter_share: n(&r["chapterShare"], share) as f32,
        chapter: (n(&r["chapterMin"], c_lo) as u32, n(&r["chapterMax"], c_hi) as u32),
    }
}

/// The learner's level: the highest level among the words they know.
pub fn learner_level(conn: &rusqlite::Connection) -> String {
    conn.query_row(
        "SELECT COALESCE(MAX(t.level), 'A1') FROM terms t JOIN term_progress p ON p.term_id = t.id
         WHERE p.status IN ('familiar', 'mastered') AND t.level IS NOT NULL",
        [],
        |r| r.get(0),
    )
    .unwrap_or_else(|_| "A1".to_string())
}

/// A fresh number from 0.0 to 1.0: the clock mixed with `seed`, so payouts
/// differ every time.
pub fn roll(seed: &str) -> f32 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325 ^ nanos;
    for byte in seed.bytes() {
        hash = (hash ^ byte as u64).wrapping_mul(0x0100_0000_01b3);
    }
    hash ^= hash >> 33;
    (hash % 10_000) as f32 / 10_000.0
}

/// Coins from a range, with a small chance of the lucky multiplier.
/// `pick` and `luck` are rolls (0.0 to 1.0). Returns (coins, lucky).
pub fn payout(range: (u32, u32), pick: f32, luck: f32) -> (u32, bool) {
    let (lo, hi) = (range.0, range.1.max(range.0));
    let coins = lo + ((hi - lo + 1) as f32 * pick.clamp(0.0, 0.9999)) as u32;
    let chance = economy()["readingRewards"]["luckyChance"].as_f64().unwrap_or(0.12) as f32;
    let times = economy()["readingRewards"]["luckyMultiplier"].as_f64().unwrap_or(3.0) as u32;
    if luck < chance {
        (coins * times.max(1), true)
    } else {
        (coins, false)
    }
}

/// How many times one book's reading aloud pays (economy.json
/// `readingRewards.paidReads`): read it again after that for practice only.
pub fn paid_reads() -> i64 {
    economy()["readingRewards"]["paidReads"].as_f64().unwrap_or(2.0) as i64
}

/// Has this chapter already paid its bonus `paid_reads()` times?
pub fn chapter_paid_out(conn: &rusqlite::Connection, chapter_id: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM ledger WHERE ref_type = 'reading_chapter' AND ref_id = ?1",
        params![chapter_id],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n >= paid_reads())
    .unwrap_or(false)
}

/// Pay `coins` for `item` (`kind` is "sentence" or "chapter"), up to
/// `paid_reads()` times ever. Returns the coins paid (0 once the limit is reached).
pub fn pay_once(tx: &Transaction, kind: &str, item: &str, coins: u32) -> Result<u32> {
    let ref_type = format!("reading_{kind}");
    let done: i64 = tx.query_row(
        "SELECT COUNT(*) FROM ledger WHERE ref_type = ?1 AND ref_id = ?2",
        params![ref_type, item],
        |r| r.get(0),
    )?;
    if done >= paid_reads() || coins == 0 {
        return Ok(0);
    }
    let at: String = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))?;
    tx.execute("UPDATE player SET coins = coins + ?1 WHERE id = 1", params![coins])?;
    tx.execute(
        "INSERT INTO ledger (at, action, coins_delta, ref_type, ref_id) VALUES (?1, 'levelup_reward', ?2, ?3, ?4)",
        params![at, coins, ref_type, item],
    )?;
    Ok(coins)
}

/// The chapter's whole sentences short enough to say in one take.
pub fn chapter_sentences(text: &str) -> Vec<String> {
    text.split("\n\n")
        .map(|p| p.trim().trim_start_matches('#').trim())
        .filter(|p| !p.is_empty())
        .flat_map(|p| p.split_inclusive(['.', '!', '?']).map(|s| s.trim().to_string()).collect::<Vec<_>>())
        .filter(|s| s.ends_with(['.', '!', '?']) && s.split_whitespace().count() >= 2 && speaking::fits_one_take(s))
        .collect()
}

/// Read a chapter aloud, sentence by sentence. `on_close` gets the coins earned.
#[component]
pub fn ReadAloud(chapter_id: String, text: String, on_close: EventHandler<u32>) -> Element {
    let theme = use_theme();
    let status = use_model(ModelKind::Pronunciation);
    let manager = use_model_manager();

    let sentences = use_hook(|| chapter_sentences(&text));
    let mut index = use_signal(|| 0usize);
    let mut tries = use_signal(|| 0u32);
    let mut recorder = use_signal(|| None::<Recorder>);
    let mut analyzing = use_signal(|| false);
    let mut scored = use_signal(|| None::<SpeakScore>);
    let mut error = use_signal(|| None::<String>);
    let mut live = use_signal(Vec::<f32>::new);
    let mut coins = use_signal(|| 0u32);
    // sentences that reached the accuracy your level needs
    let mut passed_count = use_signal(|| 0u32);
    // the last payout was a lucky ×3
    let mut lucky = use_signal(|| false);
    // this sentence has already counted toward the chapter bonus
    let mut counted = use_signal(|| false);
    let level = use_hook(|| store::read(|c| Ok(learner_level(c))).unwrap_or_else(|| "A1".to_string()));
    let rule = level_rule(&level);
    let id_for_check = chapter_id.clone();
    let practice_only = use_hook(move || store::read(|c| Ok(chapter_paid_out(c, &id_for_check))).unwrap_or(false));

    let ready = matches!(status(), ModelStatus::Ready(ModelKind::Pronunciation));
    let total = sentences.len();
    let done = index() >= total;

    // the end: pay the chapter bonus if enough sentences passed, then show it
    if done {
        let chapter = chapter_id.clone();
        let earned = coins();
        let passed_now = passed_count();
        let bonus_due = total > 0 && passed_now as f32 >= total as f32 * rule.chapter_share;
        // rolled once for this screen, paid when you tap Done
        let bonus = use_hook(|| payout(rule.chapter, roll(&chapter), roll(&format!("{chapter}!"))));
        let (bonus_coins, bonus_lucky) = if bonus_due { bonus } else { (0, false) };
        let finish = move |_: MouseEvent| {
            let paid = store::write(|tx| pay_once(tx, "chapter", &chapter, bonus_coins)).unwrap_or(0);
            if paid > 0 {
                // announced on the bus: the coin card listens (events.rs)
                crate::events::emit(crate::events::AppEvent::CoinsEarned { amount: paid, why: "read_chapter" });
            }
            on_close.call(earned + paid);
        };
        let line = theme.t("{g} of {n} sentences passed").replace("{g}", &passed_now.to_string()).replace("{n}", &total.to_string());
        let need = ((total as f32 * rule.chapter_share).ceil() as u32).to_string();
        let value = if bonus_due { format!("+{} · {} +{}", earned, theme.t("bonus"), bonus_coins) } else { format!("+{earned}") };
        return rsx! {
            div {
                class: format!(
                    "fixed inset-0 z-[60] flex items-center justify-center p-6 {} {}",
                    theme.bg(),
                    theme.text(),
                ),
                div { class: "w-full max-w-md flex flex-col items-center gap-4 text-center",
                    p { class: "text-3xl font-extrabold", {theme.t("Chapter read aloud!")} }
                    p { class: theme.muted(), "{line}" }
                    if bonus_lucky {
                        p { class: format!("text-lg font-extrabold {}", theme.tone(Tone::Gold).fg),
                            {theme.t("Lucky bonus! ×3")}
                        }
                    }
                    if !bonus_due {
                        p { class: format!("text-sm {}", theme.muted()),
                            {
                                theme
                                    .t("Pass {k} of {n} sentences for the chapter bonus.")
                                    .replace("{k}", &need)
                                    .replace("{n}", &total.to_string())
                            }
                        }
                    }
                    Pill {
                        label: "",
                        value,
                        icon: rsx! {
                            Coins { class: "size-4" }
                        },
                        tone: Tone::Gold,
                    }
                    Button {
                        label: theme.t("Done"),
                        tone: Tone::Green,
                        full_width: true,
                        onclick: finish,
                    }
                }
            }
        };
    }

    let sentence = sentences[index()].clone();
    let recording = recorder.read().is_some();
    let result = scored();
    let passed = matches!(&result, Some(r) if r.verdict != Verdict::Red);
    let pass_line = theme.t("Score {p}% or more to earn coins ({l}).").replace("{p}", &rule.pass_accuracy.to_string()).replace("{l}", &level);

    // stopping: score it, save it like a Speaking try, pay for a green
    let chapter_for_finish = chapter_id.clone();
    let sentence_for_finish = sentence.clone();
    let finish_recording = move || {
        let Some(rec) = recorder.write().take() else { return };
        let audio = rec.finish();
        if (audio.len() as f32) < TARGET_RATE as f32 * 0.4 {
            error.set(Some(theme.t("That was too short. Try again.").to_string()));
            return;
        }
        analyzing.set(true);
        let manager = manager.clone();
        let text = sentence_for_finish.clone();
        let chapter = chapter_for_finish.clone();
        spawn(async move {
            match manager.recognize_sounds(audio).await {
                Ok(heard) => {
                    let tokens: Vec<(String, f32, f32, f32)> = heard.into_iter().map(|h| (h.token, h.start, h.end, h.prob)).collect();
                    let result = speaking::score_timed(&speaking::target_sounds(&text), &speaking::heard_timed(&tokens));
                    let item = SpeakItem { text: text.clone(), phrase_id: None, term_ids: Vec::new(), source: "book", greens: 0 };
                    // good enough for your level: a random amount in its range,
                    // sometimes lucky ×3; each sentence pays once
                    let good = result.accuracy >= rule.pass_accuracy;
                    let key = format!("{chapter}:{text}");
                    // a sentence pays once per read-through (not again on a retry)
                    let first_pass = good && !*counted.peek();
                    let (amount, was_lucky) = if first_pass { payout(rule.sentence, roll(&key), roll(&format!("{key}?"))) } else { (0, false) };
                    let paid = store::write(|tx| {
                        speaking::save_attempt(tx, &item, &result)?;
                        pay_once(tx, "sentence", &key, amount)
                    })
                    .unwrap_or(0);
                    coins.set(coins() + paid);
                    lucky.set(paid > 0 && was_lucky);
                    // announced on the bus: the coin card listens (events.rs)
                    if paid > 0 {
                        crate::events::emit(crate::events::AppEvent::CoinsEarned {
                            amount: paid,
                            why: if was_lucky { "lucky" } else { "read_aloud" },
                        });
                    }
                    crate::sfx::play(if good { crate::sfx::Cue::Correct } else { crate::sfx::Cue::Tap });
                    if first_pass {
                        counted.set(true);
                        passed_count.set(passed_count() + 1);
                    }
                    tries.set(tries() + 1);
                    scored.set(Some(result));
                }
                Err(e) => error.set(Some(e)),
            }
            analyzing.set(false);
        });
    };
    let finish_for_record = finish_recording.clone();
    let record = move |_: MouseEvent| {
        if recorder.read().is_some() {
            let mut finish = finish_for_record.clone();
            finish();
            return;
        }
        match Recorder::start() {
            Ok(rec) => {
                error.set(None);
                scored.set(None);
                live.set(Vec::new());
                let meter = rec.meter();
                let (tx, mut rx) = futures_channel::mpsc::unbounded::<f32>();
                std::thread::spawn(move || {
                    while meter.running() {
                        std::thread::sleep(std::time::Duration::from_millis(80));
                        if tx.unbounded_send(meter.level()).is_err() {
                            break;
                        }
                    }
                });
                let mut finish = finish_for_record.clone();
                spawn(async move {
                    use futures_util::StreamExt;
                    let mut end = SpeechEnd::new();
                    while let Some(level) = rx.next().await {
                        {
                            let mut l = live.write();
                            l.push(level);
                            let len = l.len();
                            if len > 32 {
                                l.drain(..len - 32);
                            }
                        }
                        if end.push(level) {
                            finish();
                            break;
                        }
                    }
                });
                recorder.set(Some(rec));
            }
            Err(e) => error.set(Some(e)),
        }
    };
    let next = move |_: MouseEvent| {
        index.set(index() + 1);
        tries.set(0);
        scored.set(None);
        error.set(None);
        lucky.set(false);
        counted.set(false);
    };

    let kicker = theme.t("{i} of {n}").replace("{i}", &(index() + 1).to_string()).replace("{n}", &total.to_string());
    let earned = coins();
    let closing = move |_: MouseEvent| on_close.call(earned);
    let to_hear = sentence.clone();
    let words: Vec<(usize, String, String)> = match &result {
        Some(r) => r
            .words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let tone = match w.verdict {
                    Verdict::Green => theme.tone(Tone::Green),
                    Verdict::Yellow => theme.tone(Tone::Gold),
                    Verdict::Red => theme.tone(Tone::Coral),
                };
                (i, w.word.clone(), format!("px-2 py-1 rounded-xl text-xl font-bold border-2 {} {}", tone.soft, tone.border))
            })
            .collect(),
        None => vec![(0, sentence.clone(), "text-2xl font-bold leading-snug".to_string())],
    };
    let accuracy = result.as_ref().map(|r| format!("{}%", r.accuracy));
    let mic_label = if recording {
        theme.t("Listening… just stop talking when you're done")
    } else if result.is_some() {
        theme.t("Try again")
    } else {
        theme.t("Read it aloud")
    };
    let mic_icon = if recording { rsx! {
        Square { class: "size-5" }
    } } else { rsx! {
        Mic { class: "size-5" }
    } };
    let mic_tone = if recording { Tone::Coral } else { Tone::Green };
    let can_move_on = passed || tries() >= 3;
    let next_label = if passed { theme.t("Next sentence") } else { theme.t("Skip for now") };
    let level_bars: Vec<(usize, f32)> = live().iter().enumerate().map(|(i, v)| (i, (v * 100.0).max(6.0))).collect();

    rsx! {
        div { class: format!("fixed inset-0 z-[60] overflow-y-auto {} {}", theme.bg(), theme.text()),
            div { class: "flex items-center justify-between px-4 pt-4",
                span { class: format!("text-sm {}", theme.muted()), "{kicker}" }
                div { class: "flex items-center gap-3",
                    if earned > 0 {
                        Pill {
                            label: "",
                            value: format!("+{earned}"),
                            icon: rsx! {
                                Coins { class: "size-3.5" }
                            },
                            tone: Tone::Gold,
                            size: Size::Sm,
                        }
                    }
                    button { class: "p-1", onclick: closing,
                        X { class: "size-5" }
                    }
                }
            }
            div { class: "px-5 pt-6 pb-28 max-w-md mx-auto flex flex-col gap-5",
                Progress {
                    value: index() as f32,
                    max: total as f32,
                    tone: Tone::Green,
                }
                if !ready {
                    Card {
                        tone: Tone::Green,
                        title: theme.t("Get the listener"),
                        subtitle: theme.t("Reading aloud needs the listener. It's a free, one-time download."),
                        action_label: theme.t("Get it"),
                        on_action: move |_| crate::downloads::open_settings_at(ModelKind::Pronunciation),
                    }
                }
                div { class: "flex flex-wrap justify-center gap-2 text-center pt-4",
                    for (i , word , class) in words {
                        span { key: "{i}", class, "{word}" }
                    }
                }
                div { class: "flex justify-center",
                    Button {
                        icon: rsx! {
                            Volume2 { class: "size-5" }
                        },
                        label: theme.t("Hear it"),
                        variant: ButtonVariant::Outline,
                        tone: Tone::Blue,
                        disabled: recording || analyzing(),
                        onclick: move |_| speech::say(&to_hear),
                    }
                }
                if recording {
                    div { class: "flex items-center gap-[3px] h-12",
                        for (i , pct) in level_bars {
                            div {
                                key: "{i}",
                                class: format!("flex-1 rounded-full {}", theme.tone(Tone::Coral).fill),
                                style: "height: {pct}%",
                            }
                        }
                    }
                }
                if let Some(a) = accuracy {
                    p { class: "text-center text-4xl font-extrabold", "{a}" }
                }
                if lucky() {
                    p { class: format!("text-center font-extrabold {}", theme.tone(Tone::Gold).fg),
                        {theme.t("Lucky! ×3 coins")}
                    }
                }
                if practice_only {
                    p { class: format!("text-center text-xs {}", theme.muted()),
                        {
                            theme
                                .t(
                                    "You've already earned coins for this chapter twice. Reading it now is for practice.",
                                )
                        }
                    }
                } else {
                    p { class: format!("text-center text-xs {}", theme.muted()), "{pass_line}" }
                }
                if let Some(e) = error() {
                    p { class: format!("text-center text-sm {}", theme.tone(Tone::Coral).fg),
                        "{e}"
                    }
                }
                if can_move_on && !recording {
                    Button {
                        label: next_label,
                        icon: rsx! {
                            ArrowRight { class: "size-4" }
                        },
                        tone: Tone::Green,
                        full_width: true,
                        onclick: next,
                    }
                }
                Button {
                    label: mic_label,
                    icon: mic_icon,
                    tone: mic_tone,
                    active: recording,
                    loading: analyzing(),
                    disabled: !ready || analyzing(),
                    variant: if can_move_on && !recording { ButtonVariant::Outline } else { ButtonVariant::Solid },
                    full_width: true,
                    onclick: record,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapters_split_into_sentences_you_can_say() {
        let text = "# Il mare\n\nMarco va al mare. È contento!\n\nSara beve un caffè? Sì.";
        let s = chapter_sentences(text);
        assert_eq!(s, vec!["Marco va al mare.", "È contento!", "Sara beve un caffè?"]);
    }

    #[test]
    fn higher_levels_pay_more_and_ask_more() {
        let (a1, a2, b1, b2) = (level_rule("A1"), level_rule("A2"), level_rule("B1"), level_rule("C1"));
        assert!(a1.pass_accuracy < a2.pass_accuracy && a2.pass_accuracy < b1.pass_accuracy && b1.pass_accuracy < b2.pass_accuracy);
        assert!(a1.sentence.1 < a2.sentence.1 && a2.sentence.1 < b1.sentence.1 && b1.sentence.1 < b2.sentence.1);
        assert!(a1.chapter_share < b2.chapter_share);
    }

    #[test]
    fn payouts_vary_within_the_range() {
        assert_eq!(payout((2, 6), 0.0, 0.9), (2, false));
        assert_eq!(payout((2, 6), 0.999, 0.9), (6, false));
        let (coins, lucky) = payout((2, 6), 0.0, 0.01);
        assert!(lucky && coins == 6, "{coins}");
        assert!((0..20).map(|i| roll(&i.to_string())).all(|r| (0.0..1.0).contains(&r)));
    }
}