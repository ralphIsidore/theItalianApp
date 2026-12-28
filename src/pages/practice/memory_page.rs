//! Practice → Memory flip: turn over two cards to find a word and its
//! picture. Familiar words (which have left Matching) come back here. Each pair
//! found is a right answer in the "memory_flip" place, through the mastery loop.

use dioxus::prelude::*;
use icons::{RotateCcw, Sparkles};

use crate::app_data::use_app_data;
use crate::components::*;
use super::reward::RoundReward; // the end-of-round screen (pages/practice/reward.rs)
use crate::progress::{self, Answer, AnswerResult, Track};
use crate::screens::practice::data::{self, Game, RoundTerm};
use crate::store;

const PAIRS: usize = 6;

/// One card on the table: a term's word or its picture.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Face {
    term: usize,
    picture: bool,
}

/// Word and picture cards for each term, mixed by `seed`.
fn deal(count: usize, seed: u64) -> Vec<Face> {
    let mut cards: Vec<Face> = (0..count).flat_map(|t| [Face { term: t, picture: false }, Face { term: t, picture: true }]).collect();
    let mut x = seed | 1;
    for i in (1..cards.len()).rev() {
        // xorshift
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        cards.swap(i, (x % (i as u64 + 1)) as usize);
    }
    cards
}

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(7)
}

fn new_table() -> (Vec<RoundTerm>, Vec<Face>) {
    let round = store::read(|c| data::build_round(c, Game::Memory, PAIRS, 0.0)).unwrap_or_default();
    let cards = deal(round.len(), seed());
    (round, cards)
}

#[component]
pub fn MemoryGame(on_exit: EventHandler<()>) -> Element {
    let theme = use_theme();
    let data = use_app_data();
    let mut table = use_signal(new_table);
    // cards face up and not yet matched (two at most)
    let mut up = use_signal(Vec::<usize>::new);
    let mut found = use_signal(Vec::<usize>::new); // term indexes matched
    let mut moves = use_signal(|| 0u32);
    let mut xp = use_signal(|| 0.0f32);
    let mut coins = use_signal(|| 0u32);
    let mut learned = use_signal(Vec::<String>::new);

    let (terms, cards) = table();

    if terms.len() < 2 {
        return rsx! {
            div { class: "px-4 pt-4",
                Card {
                    title: theme.t("Not enough words for Memory flip yet"),
                    subtitle: theme.t("Play Matching first: words you learn there come back here."),
                    action_label: theme.t("Back"),
                    on_action: move |_| on_exit.call(()),
                }
            }
        };
    }

    // ── all pairs found: the reward screen ──
    if found.read().len() >= terms.len() {
        let summary = theme
            .t("{n} pairs in {t} moves")
            .replace("{n}", &terms.len().to_string())
            .replace("{t}", &moves().to_string());
        // a great round: few wasted flips
        let great = moves() as usize <= terms.len() + 2;
        return rsx! {
            RoundReward {
                game: theme.t("Memory flip"),
                score: summary,
                great,
                coins: coins(),
                xp: xp(),
                words: learned(),
                on_again: move |_| {
                    table.set(new_table());
                    up.set(Vec::new());
                    found.set(Vec::new());
                    moves.set(0);
                    xp.set(0.0);
                    coins.set(0);
                    learned.set(Vec::new());
                },
                on_done: move |_| on_exit.call(()),
            }
        };
    }

    // ── the table ──
    let counter = format!("{}/{}", found.read().len(), terms.len());
    let progress_value = found.read().len() as f32 / terms.len() as f32;
    let down = format!("rounded-2xl border h-24 flex items-center justify-center text-2xl font-extrabold {} {} {}", theme.surface(), theme.line(), theme.muted());
    let face = format!("rounded-2xl border-2 h-24 flex items-center justify-center text-center px-1 {} {}", theme.tone(Tone::Blue).soft, theme.tone(Tone::Blue).border);
    let done = format!("rounded-2xl border-2 h-24 flex items-center justify-center text-center px-1 opacity-70 {} {}", theme.tone(Tone::Green).soft, theme.tone(Tone::Green).border);

    // (card, class, label, term id when the face shows a picture)
    let shown: Vec<(usize, String, String, Option<String>)> = cards
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let t = &terms[c.term];
            let is_found = found.read().contains(&c.term);
            let is_up = up.read().contains(&i);
            let (class, label, pic) = if is_found || is_up {
                let base = if is_found { done.clone() } else { face.clone() };
                if c.picture {
                    (format!("{base} text-4xl"), t.picture.clone(), Some(t.id.clone()))
                } else {
                    (format!("{base} text-sm font-bold"), t.text.clone(), None)
                }
            } else {
                (down.clone(), "?".to_string(), None)
            };
            (i, class, label, pic)
        })
        .collect();

    let flip = move |i: usize| {
        let (terms, cards) = table();
        let c = cards[i];
        if found.read().contains(&c.term) || up.read().contains(&i) {
            return;
        }
        // two cards already up and not a pair: turn them back over first
        if up.read().len() >= 2 {
            up.set(Vec::new());
        }
        up.write().push(i);
        let open = up();
        if open.len() < 2 {
            return;
        }
        moves.set(moves() + 1);
        let (a, b) = (cards[open[0]], cards[open[1]]);
        if a.term == b.term && a.picture != b.picture {
            let term = &terms[a.term];
            let answer = Answer {
                term_id: term.id.clone(),
                activity: Game::Memory.activity().to_string(),
                track: Track::Understanding,
                result: AnswerResult::Correct,
                was_new: term.is_new,
                response_ms: None,
            };
            if let Some(outcome) = store::write(|tx| progress::record_answer(tx, &answer)) {
                xp.set(xp() + outcome.xp_added);
                coins.set(coins() + outcome.coins_added);
                if outcome.status_changes.iter().any(|(id, s)| id == &term.id && s == "familiar") {
                    learned.write().push(term.text.clone());
                }
            }
            found.write().push(a.term);
            up.set(Vec::new());
            data.refresh_after_practice();
        }
    };

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader {
                title: theme.t("Memory flip"),
                kicker: counter,
                size: Size::Sm,
                on_back: move |_| on_exit.call(()),
            }
            div { class: "px-4 flex flex-col gap-4",
                Progress { value: progress_value, tone: Tone::Blue }
                p { class: format!("text-sm text-center {}", theme.muted()), {theme.t("Find each word and its picture")} }
                div { class: "grid grid-cols-3 gap-2.5",
                    for (i , class , label , pic) in shown {
                        button {
                            class: class,
                            onclick: {
                                let mut flip = flip;
                                move |_| flip(i)
                            },
                            if let Some(term) = pic {
                                {crate::pictures::view(&term, "text-4xl", "size-20")}
                            } else {
                                "{label}"
                            }
                        }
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
    fn every_term_gets_a_word_and_a_picture() {
        for seed in 0..20 {
            let cards = deal(6, seed);
            assert_eq!(cards.len(), 12);
            for t in 0..6 {
                assert!(cards.contains(&Face { term: t, picture: false }));
                assert!(cards.contains(&Face { term: t, picture: true }));
            }
        }
    }
}
