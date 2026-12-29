//! Practice → Fill the gap (new): a sentence you've met with one word missing;
//! pick the word that fits. The missing word is one from an open Vault shelf
//! when it can be, so shelves keep moving.

use dioxus::prelude::*;
use icons::{Check, Volume2, X};

use super::game_kit::{next_random, round_seed, shuffle, use_totals};
use super::reward::RoundReward;
use crate::components::*;
use crate::progress::Track;
use crate::screens::practice::data::{self, Game, PracticeSentence};
use crate::{speech, state, store};

const ROUND_SIZE: usize = 6;

#[derive(Clone, PartialEq)]
struct Question {
    sentence: PracticeSentence,
    gap: usize,
    term_id: String,
    answer: String,
    options: Vec<String>,
}

fn new_round() -> Vec<Question> {
    let Some(root) = state::app_data_dir() else { return Vec::new() };
    let mut sentences = store::read(|c| data::practice_sentences(c, &root, ROUND_SIZE * 2)).unwrap_or_default();
    let mut state = round_seed();
    shuffle(&mut sentences, &mut state);
    // other words to offer: from the starter words and the sentences themselves
    let mut pool: Vec<String> = store::read(data::pack_terms).unwrap_or_default().into_iter().map(|t| t.text).collect();
    for s in &sentences {
        for w in &s.words {
            let clean = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_string();
            if clean.chars().count() >= 3 && !pool.iter().any(|p| p.eq_ignore_ascii_case(&clean)) {
                pool.push(clean);
            }
        }
    }
    let mut out = Vec::new();
    for sentence in sentences {
        if out.len() >= ROUND_SIZE {
            break;
        }
        let Some(Some((gap, term_id, answer))) = store::read(|c| data::gap_word(c, &sentence)) else { continue };
        let mut options = vec![answer.clone()];
        let mut tries = 0;
        while options.len() < 4 && tries < 50 && !pool.is_empty() {
            tries += 1;
            let w = &pool[(next_random(&mut state) as usize) % pool.len()];
            if !options.iter().any(|o| o.eq_ignore_ascii_case(w)) && !w.contains(' ') {
                options.push(w.clone());
            }
        }
        shuffle(&mut options, &mut state);
        out.push(Question { sentence, gap, term_id, answer, options });
    }
    out
}

#[component]
pub fn GapGame(on_exit: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut quiz = use_signal(new_round);
    let mut index = use_signal(|| 0usize);
    let mut chosen = use_signal(|| None::<String>);
    let mut totals = use_totals();

    let all = quiz();
    let total = all.len();
    if total == 0 {
        return rsx! {
            div { class: "px-4 pt-4",
                Card {
                    title: theme.t("No sentences yet"),
                    subtitle: theme.t("Read a story or unlock phrases: their sentences come here."),
                    action_label: theme.t("Back"),
                    on_action: move |_| on_exit.call(()),
                }
            }
        };
    }
    if index() >= total {
        let right = (totals.right)();
        let summary = theme.t("{n} of {t} right").replace("{n}", &right.to_string()).replace("{t}", &total.to_string());
        return rsx! {
            RoundReward {
                game: theme.t("Fill the gap"),
                score: summary,
                great: right as usize * 10 >= total * 9,
                coins: (totals.coins)(),
                xp: (totals.xp)(),
                words: (totals.learned)(),
                on_again: move |_| {
                    quiz.set(new_round());
                    index.set(0);
                    chosen.set(None);
                    totals.reset();
                },
                on_done: move |_| on_exit.call(()),
            }
        };
    }

    let q = all[index()].clone();
    let picked = chosen();
    let answered = picked.is_some();
    let was_right = picked.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&q.answer));
    // the sentence with the gap (or the answer, once picked)
    let shown: Vec<(usize, String, bool)> = q
        .sentence
        .words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if i == q.gap {
                let fill = if answered { w.clone() } else { "_____".to_string() };
                (i, fill, true)
            } else {
                (i, w.clone(), false)
            }
        })
        .collect();
    let counter = format!("{}/{}", index() + 1, total);
    let gap_class = format!("font-extrabold underline {}", theme.tone(Tone::Purple).fg);
    let base = format!("rounded-2xl border py-4 text-lg font-bold {} {}", theme.surface(), theme.line());
    let good = format!("rounded-2xl border-2 py-4 text-lg font-bold {} {}", theme.tone(Tone::Green).soft, theme.tone(Tone::Green).border);
    let bad = format!("rounded-2xl border-2 py-4 text-lg font-bold {} {}", theme.tone(Tone::Coral).soft, theme.tone(Tone::Coral).border);
    let options: Vec<(String, String)> = q
        .options
        .iter()
        .map(|o| {
            let class = if answered && o.eq_ignore_ascii_case(&q.answer) {
                good.clone()
            } else if picked.as_deref() == Some(o.as_str()) {
                bad.clone()
            } else {
                base.clone()
            };
            (o.clone(), class)
        })
        .collect();
    let feedback = if was_right { theme.t("Right!") } else { theme.t("Not quite. The answer is highlighted.") };
    let feedback_tone = if was_right { Tone::Green } else { Tone::Coral };
    let feedback_icon = if was_right { rsx! { Check { class: "size-5" } } } else { rsx! { X { class: "size-5" } } };
    let hear = q.sentence.text.clone();
    let question = q.clone();

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader { title: theme.t("Fill the gap"), kicker: counter, size: Size::Sm, on_back: move |_| on_exit.call(()) }
            div { class: "px-4 flex flex-col gap-5",
                super::game_kit::RoundBar { done: index() + answered as usize, total, tone: Tone::Purple, xp: (totals.xp)() }
                p { class: "text-2xl font-bold leading-relaxed text-center py-4",
                    for (i , w , is_gap) in shown {
                        span { key: "{i}", class: if is_gap { gap_class.clone() } else { String::new() }, "{w} " }
                    }
                }
                p { class: format!("text-sm text-center {}", theme.muted()), {theme.t("Which word fits?")} }
                div { class: "grid grid-cols-2 gap-3",
                    for (option , class) in options {
                        button {
                            class,
                            disabled: answered,
                            onclick: {
                                let option = option.clone();
                                let question = question.clone();
                                move |_| {
                                    if chosen().is_none() {
                                        let correct = option.eq_ignore_ascii_case(&question.answer);
                                        totals.answer(Game::Gap, &question.term_id, &question.answer, false, correct, Track::Understanding);
                                        speech::say(&question.sentence.text);
                                        chosen.set(Some(option.clone()));
                                    }
                                }
                            },
                            "{option}"
                        }
                    }
                }
                if answered {
                    Card { tone: feedback_tone, variant: CardVariant::Tinted, size: Size::Sm, icon: feedback_icon, title: feedback }
                    Button {
                        icon: rsx! { Volume2 { class: "size-4" } },
                        label: theme.t("Hear it"),
                        variant: ButtonVariant::Outline,
                        full_width: true,
                        onclick: move |_| speech::say(&hear),
                    }
                    Button {
                        label: theme.t("Continue"),
                        full_width: true,
                        onclick: move |_| {
                            chosen.set(None);
                            index.set(index() + 1);
                        },
                    }
                }
            }
        }
    }
}
