//! Practice → Listen and tap: hear an Italian word (no text), tap its picture.
//! Trains the ear: words you can read aren't always words you can hear.

use dioxus::prelude::*;
use icons::{Check, Volume2, X};

use super::game_kit::{next_random, round_seed, shuffle, use_totals};
use super::reward::RoundReward;
use crate::components::*;
use crate::progress::Track;
use crate::screens::practice::data::{self, Game, RoundTerm};
use crate::{speech, store};

const ROUND_SIZE: usize = 8;

#[derive(Clone, PartialEq)]
struct Question {
    term: RoundTerm,
    options: Vec<RoundTerm>,
}

fn new_quiz() -> Vec<Question> {
    let round = store::read(|c| data::build_round(c, Game::Listening, ROUND_SIZE, 0.25)).unwrap_or_default();
    let pool = store::read(data::pack_terms).unwrap_or_default();
    let mut state = round_seed();
    round
        .into_iter()
        .enumerate()
        .map(|(i, term)| {
            let mut options = data::distractors(&pool, &term.id, 3, next_random(&mut state) as usize ^ i);
            options.push(term.clone());
            shuffle(&mut options, &mut state);
            Question { term, options }
        })
        .collect()
}

#[component]
pub fn ListenGame(on_exit: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut quiz = use_signal(new_quiz);
    let mut index = use_signal(|| 0usize);
    let mut chosen = use_signal(|| None::<String>);
    let mut totals = use_totals();
    // say the first word as the round opens (later ones: on Continue)
    use_hook(move || {
        if let Some(q) = quiz.peek().first() {
            speech::say(&q.term.text);
        }
    });

    let all = quiz();
    let total = all.len();
    if total == 0 {
        return rsx! {
            div { class: "px-4 pt-4",
                Card {
                    title: theme.t("Nothing to listen to yet"),
                    subtitle: theme.t("Play Matching first: the words you meet there come back here."),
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
                game: theme.t("Listen and tap"),
                score: summary,
                great: right as usize * 10 >= total * 9,
                coins: (totals.coins)(),
                xp: (totals.xp)(),
                words: (totals.learned)(),
                on_again: move |_| {
                    let fresh = new_quiz();
                    if let Some(q) = fresh.first() {
                        speech::say(&q.term.text);
                    }
                    quiz.set(fresh);
                    index.set(0);
                    chosen.set(None);
                    totals.reset();
                },
                on_done: move |_| on_exit.call(()),
            }
        };
    }

    let q = all[index()].clone();
    let next_word = all.get(index() + 1).map(|n| n.term.text.clone());

    let picked = chosen();
    let answered = picked.is_some();
    let was_right = picked.as_deref() == Some(q.term.id.as_str());
    let counter = format!("{}/{}", index() + 1, total);
    let base = format!("rounded-2xl border h-28 flex items-center justify-center {} {}", theme.surface(), theme.line());
    let good = format!("rounded-2xl border-2 h-28 flex items-center justify-center {} {}", theme.tone(Tone::Green).soft, theme.tone(Tone::Green).border);
    let bad = format!("rounded-2xl border-2 h-28 flex items-center justify-center {} {}", theme.tone(Tone::Coral).soft, theme.tone(Tone::Coral).border);
    let options: Vec<(RoundTerm, String)> = q
        .options
        .iter()
        .map(|o| {
            let class = if answered && o.id == q.term.id {
                good.clone()
            } else if picked.as_deref() == Some(o.id.as_str()) {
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
    let word_line = q.term.text.clone();
    let replay = q.term.text.clone();
    let question = q.term.clone();

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader { title: theme.t("Listen and tap"), kicker: counter, size: Size::Sm, on_back: move |_| on_exit.call(()) }
            div { class: "px-4 flex flex-col gap-5",
                super::game_kit::RoundBar { done: index() + answered as usize, total, tone: Tone::Blue, xp: (totals.xp)() }
                div { class: "flex flex-col items-center gap-3 py-4",
                    button {
                        class: format!("size-24 rounded-full flex items-center justify-center {}", theme.tone(Tone::Blue).fill),
                        onclick: move |_| speech::say(&replay),
                        Volume2 { class: "size-10" }
                    }
                    if answered {
                        p { class: "text-3xl font-extrabold", "{word_line}" }
                    } else {
                        p { class: format!("text-sm {}", theme.muted()), {theme.t("Listen, then tap what you heard")} }
                    }
                }
                div { class: "grid grid-cols-2 gap-3",
                    for (option , class) in options {
                        button {
                            class,
                            disabled: answered,
                            onclick: {
                                let id = option.id.clone();
                                let question = question.clone();
                                move |_| {
                                    if chosen().is_none() {
                                        let correct = id == question.id;
                                        totals.answer(Game::Listening, &question.id, &question.text, question.is_new, correct, Track::Understanding);
                                        chosen.set(Some(id.clone()));
                                    }
                                }
                            },
                            {crate::pictures::view(&option.id, "text-5xl", "size-24")}
                        }
                    }
                }
                if answered {
                    Card { tone: feedback_tone, variant: CardVariant::Tinted, size: Size::Sm, icon: feedback_icon, title: feedback }
                    Button {
                        label: theme.t("Continue"),
                        full_width: true,
                        onclick: move |_| {
                            chosen.set(None);
                            index.set(index() + 1);
                            if let Some(w) = &next_word {
                                speech::say(w);
                            }
                        },
                    }
                }
            }
        }
    }
}
