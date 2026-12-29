//! Practice → Story order: three or four sentences in a row from a story
//! you've read, mixed up. Tap them back into order.

use dioxus::prelude::*;
use icons::{Check, RotateCcw, Volume2, X};

use super::game_kit::{round_seed, shuffled_differently, use_totals};
use super::reward::RoundReward;
use crate::components::*;
use crate::screens::practice::data;
use crate::{speech, state, store};

const ROUND_SIZE: usize = 4;

#[derive(Clone, PartialEq)]
struct Puzzle {
    sentences: Vec<String>,
    /// (original position, sentence), mixed
    cards: Vec<(usize, String)>,
}

fn new_round() -> Vec<Puzzle> {
    let Some(root) = state::app_data_dir() else { return Vec::new() };
    let mut runs = store::read(|c| data::story_runs(c, &root, ROUND_SIZE * 3)).unwrap_or_default();
    let mut state = round_seed();
    super::game_kit::shuffle(&mut runs, &mut state);
    runs.into_iter()
        .take(ROUND_SIZE)
        .map(|sentences| {
            let cards: Vec<(usize, String)> = sentences.iter().cloned().enumerate().collect();
            let cards = shuffled_differently(&cards, &mut state);
            Puzzle { sentences, cards }
        })
        .collect()
}

#[component]
pub fn StoryOrderGame(on_exit: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut puzzles = use_signal(new_round);
    let mut index = use_signal(|| 0usize);
    let mut placed = use_signal(Vec::<usize>::new);
    let mut checked = use_signal(|| None::<bool>);
    let mut totals = use_totals();

    let all = puzzles();
    let total = all.len();
    if total == 0 {
        return rsx! {
            div { class: "px-4 pt-4",
                Card {
                    title: theme.t("No stories yet"),
                    subtitle: theme.t("Open a story in Books: its sentences come here."),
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
                game: theme.t("Story order"),
                score: summary,
                great: right as usize * 10 >= total * 9,
                coins: (totals.coins)(),
                xp: (totals.xp)(),
                words: (totals.learned)(),
                on_again: move |_| {
                    puzzles.set(new_round());
                    index.set(0);
                    placed.set(Vec::new());
                    checked.set(None);
                    totals.reset();
                },
                on_done: move |_| on_exit.call(()),
            }
        };
    }

    let p = all[index()].clone();
    let order = placed();
    let verdict = checked();
    let full = order.len() == p.cards.len();
    // each card: its number in your order (if placed), and its class
    let cards: Vec<(usize, String, Option<usize>, String)> = p
        .cards
        .iter()
        .enumerate()
        .map(|(i, (orig, text))| {
            let at = order.iter().position(|x| *x == i);
            let class = match (verdict, at) {
                (Some(_), Some(pos)) if *orig == pos => format!("rounded-2xl border-2 p-3 text-left flex gap-3 {} {}", theme.tone(Tone::Green).soft, theme.tone(Tone::Green).border),
                (Some(_), _) => format!("rounded-2xl border-2 p-3 text-left flex gap-3 {} {}", theme.tone(Tone::Coral).soft, theme.tone(Tone::Coral).border),
                (None, Some(_)) => format!("rounded-2xl border-2 p-3 text-left flex gap-3 {} {}", theme.tone(Tone::Purple).soft, theme.tone(Tone::Purple).border),
                _ => format!("rounded-2xl border p-3 text-left flex gap-3 {} {}", theme.surface(), theme.line()),
            };
            (i, text.clone(), at, class)
        })
        .collect();
    let counter = format!("{}/{}", index() + 1, total);
    let check_p = p.clone();
    let check = move |_: MouseEvent| {
        let ok = placed().iter().enumerate().all(|(pos, &card)| check_p.cards[card].0 == pos);
        checked.set(Some(ok));
        if ok {
            totals.right_once();
        }
    };
    let story = p.sentences.join(" ");
    let feedback = if verdict == Some(true) { theme.t("Perfetto! That's the story.") } else { theme.t("Not quite. Green ones are in the right place.") };
    let feedback_tone = if verdict == Some(true) { Tone::Green } else { Tone::Coral };
    let feedback_icon = if verdict == Some(true) { rsx! { Check { class: "size-5" } } } else { rsx! { X { class: "size-5" } } };

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader { title: theme.t("Story order"), kicker: counter, size: Size::Sm, on_back: move |_| on_exit.call(()) }
            div { class: "px-4 flex flex-col gap-4",
                super::game_kit::RoundBar { done: index() + verdict.is_some() as usize, total, tone: Tone::Purple, xp: (totals.xp)() }
                p { class: format!("text-sm text-center {}", theme.muted()), {theme.t("Tap the sentences in the order they happen")} }
                for (i , text , at , class) in cards {
                    button {
                        key: "{i}",
                        class,
                        disabled: verdict.is_some(),
                        onclick: move |_| {
                            if at.is_some() {
                                placed.write().retain(|x| *x != i);
                            } else {
                                placed.write().push(i);
                            }
                        },
                        span { class: "font-extrabold w-5 shrink-0", {at.map(|n| (n + 1).to_string()).unwrap_or_default()} }
                        span { "{text}" }
                    }
                }
                if verdict.is_none() {
                    div { class: "flex gap-2",
                        Button {
                            icon: rsx! { RotateCcw { class: "size-4" } },
                            label: theme.t("Clear"),
                            variant: ButtonVariant::Outline,
                            tone: Tone::Neutral,
                            onclick: move |_| placed.set(Vec::new()),
                        }
                        Button { label: theme.t("Check"), tone: Tone::Green, full_width: true, disabled: !full, onclick: check }
                    }
                } else {
                    Card { tone: feedback_tone, variant: CardVariant::Tinted, size: Size::Sm, icon: feedback_icon, title: feedback }
                    Button {
                        icon: rsx! { Volume2 { class: "size-4" } },
                        label: theme.t("Hear the story"),
                        variant: ButtonVariant::Outline,
                        full_width: true,
                        onclick: move |_| speech::say(&story),
                    }
                    Button {
                        label: theme.t("Continue"),
                        full_width: true,
                        onclick: move |_| {
                            placed.set(Vec::new());
                            checked.set(None);
                            index.set(index() + 1);
                        },
                    }
                }
            }
        }
    }
}
