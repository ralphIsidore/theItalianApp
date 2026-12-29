//! Practice → Matching: see an Italian word and tap its picture, then see a
//! picture and tap its word. Each right answer is saved through the mastery
//! loop (progress.rs), so words move toward familiar as you play.

use dioxus::prelude::*;
use icons::{Check, RotateCcw, Sparkles, Volume2, X};

use crate::app_data::use_app_data;
use crate::components::*;
use super::reward::RoundReward; // the end-of-round screen (pages/practice/reward.rs)
use crate::progress::{self, Answer, AnswerResult, Track};
use crate::screens::practice::data::{self, Game, RoundTerm};
use crate::store;
use crate::speech;

const ROUND_SIZE: usize = 10;
const NEW_SHARE: f32 = 0.2;

/// Put a number into a translated line such as "{n} of {t} right".
fn fill2(template: &str, n: u32, t: u32) -> String {
    template.replace("{n}", &n.to_string()).replace("{t}", &t.to_string())
}

/// One question: the term to find, and which way round it is asked.
#[derive(Clone, PartialEq, Debug)]
struct Question {
    term: RoundTerm,
    /// true: show the word, tap a picture. false: show the picture, tap a word.
    word_first: bool,
    /// the answer and three others, in the order shown
    options: Vec<RoundTerm>,
}

/// A new seed every round, so answers never sit in the same boxes twice.
fn round_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(7)
}

/// splitmix64: a small, good-enough random step (no extra crate needed).
fn next_random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Mix the boxes (Fisher–Yates), so the answer can be in any of them.
fn shuffle<T>(items: &mut [T], state: &mut u64) {
    for i in (1..items.len()).rev() {
        let j = (next_random(state) % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
}

/// Every term twice: first word → picture, then picture → word in another order.
/// `seed` mixes which others show up and where the answer sits.
fn questions(round: &[RoundTerm], pool: &[RoundTerm], seed: u64) -> Vec<Question> {
    let mut state = seed;
    let mut out = Vec::new();
    let n = round.len();
    let second: Vec<usize> = (0..n).map(|i| (i * 3 + 1) % n.max(1)).collect();
    let mut order: Vec<(usize, bool)> = (0..n).map(|i| (i, true)).collect();
    let mut seen = vec![false; n];
    for i in second {
        // (i * 3 + 1) % n can repeat when n is a multiple of 3: fill gaps in order
        let pick = if seen[i] { (0..n).find(|j| !seen[*j]).unwrap_or(i) } else { i };
        seen[pick] = true;
        order.push((pick, false));
    }
    for (q, (i, word_first)) in order.into_iter().enumerate() {
        let term = round[i].clone();
        let mut options = data::distractors(pool, &term.id, 3, (next_random(&mut state) as usize) ^ (q * 5 + i));
        options.push(term.clone());
        // the answer goes in a random box, different every question and round
        shuffle(&mut options, &mut state);
        out.push(Question { term, word_first, options });
    }
    out
}

fn new_round() -> (Vec<RoundTerm>, Vec<RoundTerm>) {
    let round = store::read(|c| data::build_round(c, Game::Matching, ROUND_SIZE, NEW_SHARE)).unwrap_or_default();
    let pool = store::read(data::pack_terms).unwrap_or_default();
    (round, pool)
}

#[component]
pub fn MatchGame(on_exit: EventHandler<()>) -> Element {
    let theme = use_theme();
    let data = use_app_data();
    let mut quiz = use_signal(|| {
        let (round, pool) = new_round();
        questions(&round, &pool, round_seed())
    });
    let mut index = use_signal(|| 0usize);
    let mut chosen = use_signal(|| None::<String>);
    let mut right = use_signal(|| 0u32);
    let mut xp = use_signal(|| 0.0f32);
    let mut coins = use_signal(|| 0u32);
    let mut learned = use_signal(Vec::<String>::new);

    let all = quiz();
    let total = all.len();

    // ── nothing to practise (no starter words in this database) ──
    if total == 0 {
        return rsx! {
            div { class: "px-4 pt-4",
                Card {
                    title: theme.t("No words for Matching right now"),
                    subtitle: theme.t("Familiar words come back in Memory flip. New words arrive as you learn."),
                    action_label: theme.t("Back"),
                    on_action: move |_| on_exit.call(()),
                }
            }
        };
    }

    // ── round finished: the reward screen ──
    if index() >= total {
        let summary = fill2(theme.t("{n} of {t} right"), right(), total as u32);
        return rsx! {
            RoundReward {
                game: theme.t("Matching"),
                score: summary,
                great: right() as usize * 10 >= total * 9,
                coins: coins(),
                xp: xp(),
                words: learned(),
                on_again: move |_| {
                    let (round, pool) = new_round();
                    quiz.set(questions(&round, &pool, round_seed()));
                    index.set(0);
                    chosen.set(None);
                    right.set(0);
                    xp.set(0.0);
                    coins.set(0);
                    learned.set(Vec::new());
                },
                on_done: move |_| on_exit.call(()),
            }
        };
    }

    // ── a question ──
    let q = all[index()].clone();
    let picked = chosen();
    let answered = picked.is_some();
    let was_right = picked.as_deref() == Some(q.term.id.as_str());
    let instruction = if q.word_first { theme.t("Tap the picture") } else { theme.t("Tap the word") };
    let counter = format!("{}/{}", index() + 1, total);
    let feedback = if was_right { theme.t("Right!") } else { theme.t("Not quite. The answer is highlighted.") };
    let feedback_tone = if was_right { Tone::Green } else { Tone::Coral };
    let next_label = if index() + 1 >= total { theme.t("See results") } else { theme.t("Continue") };
    let feedback_icon = if was_right { rsx! { Check { class: "size-5" } } } else { rsx! { X { class: "size-5" } } };

    let base = format!("rounded-2xl border transition active:scale-[0.98] {} {}", theme.surface(), theme.line());
    let good = format!("rounded-2xl border-2 {} {}", theme.tone(Tone::Green).soft, theme.tone(Tone::Green).border);
    let bad = format!("rounded-2xl border-2 {} {}", theme.tone(Tone::Coral).soft, theme.tone(Tone::Coral).border);
    let size = if q.word_first { "h-28 text-5xl" } else { "h-20 text-lg font-bold px-2" };

    let options: Vec<(RoundTerm, String)> = q
        .options
        .iter()
        .map(|o| {
            let skin = if answered && o.id == q.term.id {
                good.clone()
            } else if picked.as_deref() == Some(o.id.as_str()) {
                bad.clone()
            } else {
                base.clone()
            };
            (o.clone(), format!("{skin} {size} flex items-center justify-center text-center"))
        })
        .collect();

    let question_term = q.term.clone();
    let choose = move |id: String| {
        if chosen().is_some() {
            return;
        }
        let correct = id == question_term.id;
        let answer = Answer {
            term_id: question_term.id.clone(),
            activity: Game::Matching.activity().to_string(),
            track: Track::Understanding,
            result: if correct { AnswerResult::Correct } else { AnswerResult::Incorrect },
            was_new: question_term.is_new,
            response_ms: None,
        };
        if let Some(outcome) = store::write(|tx| progress::record_answer(tx, &answer)) {
            xp.set(xp() + outcome.xp_added);
                coins.set(coins() + outcome.coins_added);
            for (term, status) in outcome.status_changes {
                if status == "familiar" && term == question_term.id {
                    learned.write().push(question_term.text.clone());
                }
            }
        }
        crate::sfx::play(if correct { crate::sfx::Cue::Correct } else { crate::sfx::Cue::Wrong });
        if correct {
            right.set(right() + 1);
            // hear the word as soon as you get it right
            speech::say(&question_term.text);
        }
        chosen.set(Some(id));
    };

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader {
                title: theme.t("Matching"),
                kicker: counter,
                size: Size::Sm,
                on_back: move |_| on_exit.call(()),
            }
            div { class: "px-4 flex flex-col gap-5",
                super::game_kit::RoundBar { done: index() + answered as usize, total, tone: Tone::Green, xp: xp() }

                div { class: "flex flex-col items-center gap-2 py-4 text-center",
                    if q.word_first {
                        div { class: "text-4xl font-extrabold", "{q.term.text}" }
                    } else {
                        {crate::pictures::view(&q.term.id, "text-7xl", "size-36")}
                    }
                    p { class: format!("text-sm {}", theme.muted()), {instruction} }
                }

                div { class: "grid grid-cols-2 gap-3",
                    for (option , class) in options {
                        button {
                            class: class,
                            disabled: answered,
                            onclick: {
                                let id = option.id.clone();
                                let mut choose = choose.clone();
                                move |_| choose(id.clone())
                            },
                            if q.word_first {
                                {crate::pictures::view(&option.id, "text-5xl", "size-24")}
                            } else {
                                "{option.text}"
                            }
                        }
                    }
                }

                if answered {
                    Card {
                        tone: feedback_tone,
                        variant: CardVariant::Tinted,
                        size: Size::Sm,
                        icon: feedback_icon,
                        title: feedback,
                    }
                    Button {
                        label: format!("{} · {}", theme.t("Hear it"), q.term.text),
                        icon: rsx! { Volume2 { class: "size-4" } },
                        variant: ButtonVariant::Outline,
                        full_width: true,
                        onclick: {
                            let text = q.term.text.clone();
                            move |_| speech::say(&text)
                        },
                    }
                    Button {
                        label: next_label,
                        full_width: true,
                        onclick: move |_| {
                            chosen.set(None);
                            index.set(index() + 1);
                            data.refresh_after_practice();
                        },
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(id: &str) -> RoundTerm {
        RoundTerm { id: id.into(), text: id.into(), picture: "x".into(), status: "locked".into(), points: 0.0, is_new: true }
    }

    #[test]
    fn the_answer_moves_around() {
        let round: Vec<RoundTerm> = (0..6).map(|i| term(&format!("t{i}"))).collect();
        let pool: Vec<RoundTerm> = (0..20).map(|i| term(&format!("t{i}"))).collect();
        let mut seen = [0u32; 4];
        for seed in 0..20u64 {
            for q in questions(&round, &pool, seed) {
                let at = q.options.iter().position(|o| o.id == q.term.id).unwrap();
                seen[at] += 1;
            }
        }
        // every box holds the answer sometimes, none holds it most of the time
        let total: u32 = seen.iter().sum();
        for count in seen {
            assert!(count > 0 && count < total / 2, "{seen:?}");
        }
        // two rounds with different seeds don't put answers in the same boxes
        let a: Vec<usize> = questions(&round, &pool, 1).iter().map(|q| q.options.iter().position(|o| o.id == q.term.id).unwrap()).collect();
        let b: Vec<usize> = questions(&round, &pool, 2).iter().map(|q| q.options.iter().position(|o| o.id == q.term.id).unwrap()).collect();
        assert_ne!(a, b);
    }

    #[test]
    fn every_term_is_asked_both_ways() {
        for n in 1..=10 {
            let round: Vec<RoundTerm> = (0..n).map(|i| term(&format!("t{i}"))).collect();
            let pool: Vec<RoundTerm> = (0..20).map(|i| term(&format!("t{i}"))).collect();
            let qs = questions(&round, &pool, n as u64 * 31 + 1);
            assert_eq!(qs.len(), 2 * n);
            for t in &round {
                assert_eq!(qs.iter().filter(|q| q.term.id == t.id && q.word_first).count(), 1);
                assert_eq!(qs.iter().filter(|q| q.term.id == t.id && !q.word_first).count(), 1);
            }
            for q in &qs {
                assert_eq!(q.options.len(), 4);
                assert_eq!(q.options.iter().filter(|o| o.id == q.term.id).count(), 1);
            }
        }
    }
}
