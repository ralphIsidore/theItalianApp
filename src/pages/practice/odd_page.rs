//! Practice → Odd one out: four pictured words, three from one Vault theme
//! (food, home, family…). Tap the one that doesn't belong.

use dioxus::prelude::*;
use icons::{Check, X};

use super::game_kit::{round_seed, use_totals};
use super::reward::RoundReward;
use crate::components::*;
use crate::progress::Track;
use crate::screens::practice::data::{self, Game, OddSet};
use crate::{speech, store};

const ROUND_SIZE: usize = 8;

fn new_round() -> Vec<OddSet> {
    store::read(|c| data::odd_sets(c, ROUND_SIZE, round_seed())).unwrap_or_default()
}

#[component]
pub fn OddGame(on_exit: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut sets = use_signal(new_round);
    let mut index = use_signal(|| 0usize);
    let mut chosen = use_signal(|| None::<String>);
    let mut totals = use_totals();

    let all = sets();
    let total = all.len();
    if total == 0 {
        return rsx! {
            div { class: "px-4 pt-4",
                Card {
                    title: theme.t("Not enough words yet"),
                    subtitle: theme.t("This game needs a few pictured words from two Vault themes."),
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
                game: theme.t("Odd one out"),
                score: summary,
                great: right as usize * 10 >= total * 9,
                coins: (totals.coins)(),
                xp: (totals.xp)(),
                words: (totals.learned)(),
                on_again: move |_| {
                    sets.set(new_round());
                    index.set(0);
                    chosen.set(None);
                    totals.reset();
                },
                on_done: move |_| on_exit.call(()),
            }
        };
    }

    let set = all[index()].clone();
    let picked = chosen();
    let answered = picked.is_some();
    let was_right = picked.as_deref() == Some(set.odd.as_str());
    let counter = format!("{}/{}", index() + 1, total);
    let base = format!("rounded-2xl border p-3 flex flex-col items-center gap-1 {} {}", theme.surface(), theme.line());
    let good = format!("rounded-2xl border-2 p-3 flex flex-col items-center gap-1 {} {}", theme.tone(Tone::Green).soft, theme.tone(Tone::Green).border);
    let bad = format!("rounded-2xl border-2 p-3 flex flex-col items-center gap-1 {} {}", theme.tone(Tone::Coral).soft, theme.tone(Tone::Coral).border);
    let items: Vec<(String, String, String)> = set
        .items
        .iter()
        .map(|t| {
            let class = if answered && t.id == set.odd {
                good.clone()
            } else if picked.as_deref() == Some(t.id.as_str()) {
                bad.clone()
            } else {
                base.clone()
            };
            (t.id.clone(), t.text.clone(), class)
        })
        .collect();
    let explain = theme.t("The others are all \"{t}\".").replace("{t}", &set.theme);
    let feedback = if was_right { theme.t("Right!") } else { theme.t("Not quite. The answer is highlighted.") };
    let feedback_tone = if was_right { Tone::Green } else { Tone::Coral };
    let feedback_icon = if was_right { rsx! { Check { class: "size-5" } } } else { rsx! { X { class: "size-5" } } };
    let current = set.clone();

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader { title: theme.t("Odd one out"), kicker: counter, size: Size::Sm, on_back: move |_| on_exit.call(()) }
            div { class: "px-4 flex flex-col gap-5",
                super::game_kit::RoundBar { done: index() + answered as usize, total, tone: Tone::Coral, xp: (totals.xp)() }
                p { class: format!("text-sm text-center {}", theme.muted()), {theme.t("Which one doesn't belong?")} }
                div { class: "grid grid-cols-2 gap-3",
                    for (id , text , class) in items {
                        button {
                            class,
                            disabled: answered,
                            onclick: {
                                let id = id.clone();
                                let text = text.clone();
                                let current = current.clone();
                                move |_| {
                                    if chosen().is_none() {
                                        let correct = id == current.odd;
                                        // the odd word gets the answer
                                        let odd_text = current.items.iter().find(|t| t.id == current.odd).map(|t| t.text.clone()).unwrap_or_default();
                                        totals.answer(Game::OddOne, &current.odd, &odd_text, false, correct, Track::Understanding);
                                        speech::say(&text);
                                        chosen.set(Some(id.clone()));
                                    }
                                }
                            },
                            {crate::pictures::view(&id, "text-5xl", "size-20")}
                            span { class: "font-bold", "{text}" }
                        }
                    }
                }
                if answered {
                    Card { tone: feedback_tone, variant: CardVariant::Tinted, size: Size::Sm, icon: feedback_icon, title: feedback, subtitle: explain }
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
