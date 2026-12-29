//! Practice → Listen and tap: hear an Italian word and tap its picture.
//! Each right answer is saved through the mastery loop (progress.rs), so
//! words move toward familiar as you play. The activity is `listen_tap`,
//! which feeds the "ear" stat (see rules.json `stats.sources`).

use dioxus::prelude::*;
use icons::{Check, Volume2, X};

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

/// One question: the word you hear, and four pictures to pick from.
#[derive(Clone, PartialEq, Debug)]
struct Question {
    term: RoundTerm,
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

/// One question per term: the word is played, and the pictures to tap are
/// the answer plus three distractors, shuffled.
fn questions(round: &[RoundTerm], pool: &[RoundTerm], seed: u64) -> Vec<Question> {
    let mut state = seed;
    let mut out = Vec::new();
    for (q, term) in round.iter().enumerate() {
        let mut options = data::distractors(pool, &term.id, 3, (next_random(&mut state) as usize) ^ (q * 5 + 1));
        options.push(term.clone());
        // the answer goes in a random box, different every question and round
        shuffle(&mut options, &mut state);
        out.push(Question { term: term.clone(), options });
    }
    out
}

fn new_round() -> (Vec<RoundTerm>, Vec<RoundTerm>) {
    let round = store::read(|c| data::build_round(c, Game::Listening, ROUND_SIZE, NEW_SHARE)).unwrap_or_default();
    let pool = store::read(data::pack_terms).unwrap_or_default();
    (round, pool)
}

#[component]
pub fn ListenTapGame(on_exit: EventHandler<()>) -> Element {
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

    // ── nothing to practise ──
    if total == 0 {
        return rsx! {
            div { class: "px-4 pt-4",
                Card {
                    title: theme.t("No words for Listen and tap right now"),
                    subtitle: theme.t("Learn a few words first, then come back."),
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
                game: theme.t("Listen and tap"),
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

    // play the word for the current question; reruns when the question changes
    use_effect(move || {
        let i = index();
        let all = quiz();
        if let Some(q) = all.get(i) {
            speech::say(&q.term.text);
        }
    });

    // ── a question ──
    let q = all[index()].clone();
    let picked = chosen();
    let answered = picked.is_some();
    let was_right = picked.as_deref() == Some(q.term.id.as_str());
    let counter = format!("{}/{}", index() + 1, total);
    let progress_value = index() as f32 / total as f32;
    let feedback = if was_right { theme.t("Right!") } else { theme.t("Not quite. The answer is highlighted.") };
    let feedback_tone = if was_right { Tone::Green } else { Tone::Coral };
    let next_label = if index() + 1 >= total { theme.t("See results") } else { theme.t("Continue") };
    let feedback_icon = if was_right { rsx! {
        Check { class: "size-5" }
    } } else { rsx! {
        X { class: "size-5" }
    } };

    let base = format!("rounded-2xl border transition active:scale-[0.98] {} {}", theme.surface(), theme.line());
    let good = format!("rounded-2xl border-2 {} {}", theme.tone(Tone::Green).soft, theme.tone(Tone::Green).border);
    let bad = format!("rounded-2xl border-2 {} {}", theme.tone(Tone::Coral).soft, theme.tone(Tone::Coral).border);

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
            (o.clone(), format!("{skin} h-28 flex items-center justify-center text-center"))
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
            activity: Game::Listening.activity().to_string(),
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
        if correct {
            right.set(right() + 1);
        }
        chosen.set(Some(id));
    };

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader {
                title: theme.t("Listen and tap"),
                kicker: counter,
                size: Size::Sm,
                on_back: move |_| on_exit.call(()),
            }
            div { class: "px-4 flex flex-col gap-5",
                Progress { value: progress_value, tone: Tone::Blue }

                div { class: "flex flex-col items-center gap-3 py-4",
                    Button {
                        label: theme.t("Hear it again"),
                        icon: rsx! {
                            Volume2 { class: "size-6" }
                        },
                        tone: Tone::Blue,
                        variant: ButtonVariant::Outline,
                        onclick: {
                            let text = q.term.text.clone();
                            move |_| speech::say(&text)
                        },
                    }
                    p { class: format!("text-sm {}", theme.muted()),
                        {theme.t("Tap the picture you hear")}
                    }
                }

                div { class: "grid grid-cols-2 gap-3",
                    for (option , class) in options {
                        button {
                            class,
                            disabled: answered,
                            onclick: {
                                let id = option.id.clone();
                                let mut choose = choose.clone();
                                move |_| choose(id.clone())
                            },
                            {crate::pictures::view(&option.id, "text-5xl", "size-24")}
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
                        subtitle: q.term.text.clone(),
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
        let total: u32 = seen.iter().sum();
        for count in seen {
            assert!(count > 0 && count < total / 2, "{seen:?}");
        }
    }

    #[test]
    fn every_term_is_asked_once_with_four_options() {
        for n in 1..=10 {
            let round: Vec<RoundTerm> = (0..n).map(|i| term(&format!("t{i}"))).collect();
            let pool: Vec<RoundTerm> = (0..20).map(|i| term(&format!("t{i}"))).collect();
            let qs = questions(&round, &pool, n as u64 * 31 + 1);
            assert_eq!(qs.len(), n);
            for t in &round {
                assert_eq!(qs.iter().filter(|q| q.term.id == t.id).count(), 1);
            }
            for q in &qs {
                assert_eq!(q.options.len(), 4);
                assert_eq!(q.options.iter().filter(|o| o.id == q.term.id).count(), 1);
            }
        }
    }
}