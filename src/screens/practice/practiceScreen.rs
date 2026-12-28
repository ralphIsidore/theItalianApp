//! The Practice tab: the next round at a glance, then games, pronunciation,
//! chat and singing. Matching is playable now; the other games show as coming.
//! All text is English here; the Italian comes from data/strings/it.json.

use dioxus::prelude::*;
use icons::{Ban, Blocks, Check, Ear, Gamepad2, Layers, Link2, ListOrdered, MessageCircle, Mic, Music, Play};

use super::data::{self, Game, SessionMix};
use crate::app_data::use_app_data;
use crate::components::*;
use crate::pages::*; // MatchGame, MemoryGame, PracticeSpeak
use crate::store;

/// Put numbers into a translated line such as "{l} learning · {n} new · about {m} min".
fn fill3(template: &str, l: u32, n: u32, m: u32) -> String {
    template
        .replace("{l}", &l.to_string())
        .replace("{n}", &n.to_string())
        .replace("{m}", &m.to_string())
}

/// The games on the Games tab: (name, tone, playable).
const GAMES: [(&str, Tone, bool); 6] = [
    ("Matching", Tone::Green, true),
    ("Listen and tap", Tone::Blue, false),
    ("Build the sentence", Tone::Gold, false),
    ("Odd one out", Tone::Coral, false),
    ("Story order", Tone::Purple, false),
    ("Memory flip", Tone::Blue, true),
];

fn game_icon(i: usize) -> Element {
    match i {
        0 => rsx! {
            Link2 { class: "size-5" }
        },
        1 => rsx! {
            Ear { class: "size-5" }
        },
        2 => rsx! {
            Blocks { class: "size-5" }
        },
        3 => rsx! {
            Ban { class: "size-5" }
        },
        4 => rsx! {
            ListOrdered { class: "size-5" }
        },
        _ => rsx! {
            Layers { class: "size-5" }
        },
    }
}

#[component]
pub fn PracticeScreen() -> Element {
    let theme = use_theme();
    let app = use_app_data();
    let tab = use_signal(|| 0usize);
    let mut playing = use_signal(|| None::<Game>);

    let exit = move |_: ()| {
        playing.set(None);
        app.refresh_after_practice();
    };
    match playing() {
        Some(Game::Matching) => return rsx! {
            MatchGame { on_exit: exit }
        },
        Some(Game::Memory) => return rsx! {
            MemoryGame { on_exit: exit }
        },
        None => {}
    }

    // read again on every visit, so it follows what you just practised
    let (next_game, mix) = store::read(data::session_mix).unwrap_or((Game::Matching, SessionMix::default()));
    let ready = mix.learning + mix.new;
    let ready_line = theme.t("{n} terms ready").replace("{n}", &ready.to_string());
    let mix_line = fill3(theme.t("{l} learning · {n} new · about {m} min"), mix.learning, mix.new, mix.minutes);
    let card_class = format!(
        "rounded-3xl border p-4 flex items-center gap-3.5 {} {}",
        theme.tone(Tone::Green).wash,
        theme.tone(Tone::Green).border
    );

    let tabs = vec![
        Tab::new("Games", || rsx! { Gamepad2 { class: "size-5" } }),
        Tab::new("Pronounce", || rsx! { Mic { class: "size-5" } }),
        Tab::new("Chat", || rsx! { MessageCircle { class: "size-5" } }),
        Tab::new("Sing", || rsx! { Music { class: "size-5" } }),
    ];

    rsx! {
        // layout: explicit viewport height so the scroll region is always bounded
        div { class: format!("h-dvh flex flex-col overflow-hidden {} {}", theme.bg(), theme.text()),
            ScreenHeader { title: theme.t("Practice"), size: Size::Lg }

            div { class: "px-4 pb-4 shrink-0",
                div { class: card_class,
                    div { class: "flex-1 min-w-0",
                        div { class: "text-2xl font-extrabold leading-tight", "{ready_line}" }
                        div { class: format!("text-sm {}", theme.tone(Tone::Green).fg),
                            "{mix_line}"
                        }
                    }
                    Button {
                        label: theme.t("Start"),
                        icon: rsx! {
                            Play { class: "size-4" }
                        },
                        tone: Tone::Green,
                        disabled: ready == 0,
                        onclick: move |_| playing.set(Some(next_game)),
                    }
                }
            }

            div { class: "shrink-0",
                TopTabs { tabs, active: tab }
            }

            // layout: min-h-0 lets flex-1 actually shrink and scroll; pb-28 inside the scroller
            div { class: "flex-1 min-h-0 overflow-y-auto px-4 pt-4 pb-28 flex flex-col gap-4",
                match tab() {
                    0 => rsx! {
                        GameGrid { on_play: move |g: Game| playing.set(Some(g)) }
                    },
                    1 => rsx! {
                        PracticeSpeak {}
                    },
                    2 => rsx! {
                        Card {
                            icon: rsx! {
                                MessageCircle { class: "size-5" }
                            },
                            title: theme.t("Chat is coming soon"),
                            subtitle: theme.t("Talk with Giulia at the bar, using the words you know."),
                        }
                    },
                    _ => rsx! {
                        Card {
                            icon: rsx! {
                                Music { class: "size-5" }
                            },
                            title: theme.t("Singing is coming soon"),
                            subtitle: theme.t("Sing along to songs built from your words."),
                        }
                    },
                }
                div { class: format!("flex items-center gap-2 text-xs {}", theme.muted()),
                    Check { class: "size-3.5" }
                    {theme.t("Quit any time. Nothing is lost.")}
                }
            }
        }
    }
}

/// The 2-column grid of games. Only playable games respond to a tap.
#[component]
fn GameGrid(on_play: EventHandler<Game>) -> Element {
    let theme = use_theme();
    let tiles: Vec<Element> = GAMES
        .iter()
        .enumerate()
        .map(|(i, (name, tone, playable))| {
            let state = if *playable { TileState::Normal } else { TileState::Locked };
            let meta = if *playable { theme.t("Ready to play") } else { theme.t("Coming soon") };
            rsx! {
                Tile {
                    title: theme.t(name),
                    meta,
                    icon: game_icon(i),
                    tone: *tone,
                    state,
                    onclick: move |_| {
                        let game = if i == 5 { Game::Memory } else { Game::Matching };
                        on_play.call(game)
                    },
                }
            }
        })
        .collect();

    rsx! {
        // layout: inline grid-auto-rows guarantees equal card heights even if
        // Tailwind arbitrary-value classes aren't generated
        div { class: "grid grid-cols-2 gap-3", style: "grid-auto-rows: 150px;",
            for tile in tiles {
                {tile}
            }
        }
    }
}