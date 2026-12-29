//! Practice → Build the sentence: hear a sentence, then tap its words back
//! into order. Sentences come from phrases and stories you've read.

use dioxus::prelude::*;
use icons::{Check, RotateCcw, Volume2, X};

use super::game_kit::{round_seed, shuffled_differently, use_totals};
use super::reward::RoundReward;
use crate::components::*;
use crate::progress::Track;
use crate::screens::practice::data::{self, Game, PracticeSentence};
use crate::{speech, state, store};

const ROUND_SIZE: usize = 5;

#[derive(Clone, PartialEq)]
struct Puzzle {
    sentence: PracticeSentence,
    /// the words, mixed: (original position, word)
    tiles: Vec<(usize, String)>,
}

fn new_round() -> Vec<Puzzle> {
    let Some(root) = state::app_data_dir() else { return Vec::new() };
    let mut all = store::read(|c| data::practice_sentences(c, &root, ROUND_SIZE)).unwrap_or_default();
    let mut state = round_seed();
    super::game_kit::shuffle(&mut all, &mut state);
    all.into_iter()
        .take(ROUND_SIZE)
        .map(|sentence| {
            let tiles: Vec<(usize, String)> = sentence.words.iter().cloned().enumerate().collect();
            let tiles = shuffled_differently(&tiles, &mut state);
            Puzzle { sentence, tiles }
        })
        .collect()
}

/// Words compared loosely: case and punctuation don't matter (two "la" are the same).
fn same_word(a: &str, b: &str) -> bool {
    let clean = |s: &str| s.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_lowercase();
    clean(a) == clean(b)
}

#[component]
pub fn BuildGame(on_exit: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut puzzles = use_signal(new_round);
    let mut index = use_signal(|| 0usize);
    // tile indexes placed so far, in order
    let mut placed = use_signal(Vec::<usize>::new);
    let mut checked = use_signal(|| None::<bool>);
    let mut totals = use_totals();

    let all = puzzles();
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
                game: theme.t("Build the sentence"),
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
    let built: Vec<(usize, String)> = order.iter().map(|&t| (t, p.tiles[t].1.clone())).collect();
    let left: Vec<(usize, String)> = p.tiles.iter().enumerate().filter(|(i, _)| !order.contains(i)).map(|(i, (_, w))| (i, w.clone())).collect();
    let full = order.len() == p.tiles.len();
    let verdict = checked();
    let counter = format!("{}/{}", index() + 1, total);
    let hear = p.sentence.text.clone();
    let answer_line = p.sentence.text.clone();
    let tile_class = format!("px-3 py-2 rounded-xl border text-lg font-semibold {} {}", theme.surface(), theme.line());
    let placed_class = format!("px-3 py-2 rounded-xl border-2 text-lg font-semibold {} {}", theme.tone(Tone::Gold).soft, theme.tone(Tone::Gold).border);
    let check_p = p.clone();
    let check = move |_: MouseEvent| {
        let words: Vec<String> = placed().iter().map(|&t| check_p.tiles[t].1.clone()).collect();
        let ok = words.len() == check_p.sentence.words.len()
            && words.iter().zip(check_p.sentence.words.iter()).all(|(a, b)| same_word(a, b));
        checked.set(Some(ok));
        // the sentence's best word to practise gets the answer
        if let Some(Some((_, term, shown))) = store::read(|c| data::gap_word(c, &check_p.sentence)) {
            totals.answer(Game::Build, &term, &shown, false, ok, Track::Understanding);
        } else if ok {
            totals.right_once();
        }
        speech::say(&check_p.sentence.text);
    };
    let feedback = match verdict {
        Some(true) => theme.t("Perfetto! That's the sentence."),
        _ => theme.t("Not quite. Here's how it goes:"),
    };
    let feedback_tone = if verdict == Some(true) { Tone::Green } else { Tone::Coral };
    let feedback_icon = if verdict == Some(true) { rsx! { Check { class: "size-5" } } } else { rsx! { X { class: "size-5" } } };

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader { title: theme.t("Build the sentence"), kicker: counter, size: Size::Sm, on_back: move |_| on_exit.call(()) }
            div { class: "px-4 flex flex-col gap-5",
                super::game_kit::RoundBar { done: index() + verdict.is_some() as usize, total, tone: Tone::Gold, xp: (totals.xp)() }
                div { class: "flex items-center justify-between",
                    p { class: format!("text-sm {}", theme.muted()), {theme.t("Tap the words in order")} }
                    Button {
                        icon: rsx! { Volume2 { class: "size-4" } },
                        label: theme.t("Hear it"),
                        variant: ButtonVariant::Outline,
                        tone: Tone::Blue,
                        size: Size::Sm,
                        onclick: move |_| speech::say(&hear),
                    }
                }
                // the sentence so far: tap a word to send it back
                div { class: format!("min-h-24 rounded-2xl border-2 border-dashed p-3 flex flex-wrap gap-2 {}", theme.line()),
                    for (t , w) in built {
                        button {
                            key: "{t}",
                            class: placed_class.clone(),
                            disabled: verdict.is_some(),
                            onclick: move |_| placed.write().retain(|x| *x != t),
                            "{w}"
                        }
                    }
                }
                // the words left
                div { class: "flex flex-wrap gap-2 justify-center",
                    for (t , w) in left {
                        button {
                            key: "{t}",
                            class: tile_class.clone(),
                            disabled: verdict.is_some(),
                            onclick: move |_| placed.write().push(t),
                            "{w}"
                        }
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
                    Card { tone: feedback_tone, variant: CardVariant::Tinted, size: Size::Sm, icon: feedback_icon, title: feedback, subtitle: answer_line }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_order_ignores_case_and_commas() {
        assert!(same_word("Ciao,", "ciao"));
        assert!(same_word("l'acqua", "L'acqua."));
        assert!(!same_word("casa", "cosa"));
    }
}
