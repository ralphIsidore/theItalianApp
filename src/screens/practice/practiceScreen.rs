//! The Practice tab: the next round at a glance, then games, pronunciation,
//! chat and singing. Matching is playable now; the other games show as coming.
//! All text is English here; the Italian comes from data/strings/it.json.

use dioxus::prelude::*;
use icons::{Ban, Blocks, Check, Ear, Gamepad2, Layers, Link2, ListOrdered, MessageCircle, Mic, Music, Pencil, Play};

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

/// The games on the Games tab: (name, what it trains, tone, game).
const GAMES: [(&str, &str, Tone, Game); 7] = [
    ("Matching", "Word and picture", Tone::Green, Game::Matching),
    ("Listen and tap", "Hear it, find it", Tone::Blue, Game::Listening),
    ("Build the sentence", "Words in order", Tone::Gold, Game::Build),
    ("Fill the gap", "The missing word", Tone::Purple, Game::Gap),
    ("Odd one out", "What doesn't belong", Tone::Coral, Game::OddOne),
    ("Story order", "Sentences in order", Tone::Purple, Game::StoryOrder),
    ("Memory flip", "Find the pairs", Tone::Blue, Game::Memory),
];

fn game_icon(game: Game) -> Element {
    match game {
        Game::Matching => rsx! { Link2 { class: "size-5" } },
        Game::Listening => rsx! { Ear { class: "size-5" } },
        Game::Build => rsx! { Blocks { class: "size-5" } },
        Game::Gap => rsx! { Pencil { class: "size-5" } },
        Game::OddOne => rsx! { Ban { class: "size-5" } },
        Game::StoryOrder => rsx! { ListOrdered { class: "size-5" } },
        Game::Memory => rsx! { Layers { class: "size-5" } },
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
        Some(Game::Matching) => return rsx! { MatchGame { on_exit: exit } },
        Some(Game::Memory) => return rsx! { MemoryGame { on_exit: exit } },
        Some(Game::Listening) => return rsx! { ListenGame { on_exit: exit } },
        Some(Game::Build) => return rsx! { BuildGame { on_exit: exit } },
        Some(Game::Gap) => return rsx! { GapGame { on_exit: exit } },
        Some(Game::OddOne) => return rsx! { OddGame { on_exit: exit } },
        Some(Game::StoryOrder) => return rsx! { StoryOrderGame { on_exit: exit } },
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
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader { title: theme.t("Practice"), size: Size::Lg }

            div { class: "px-4 pb-4",
                div { class: card_class,
                    div { class: "flex-1 min-w-0",
                        div { class: "text-2xl font-extrabold", "{ready_line}" }
                        div { class: format!("text-sm {}", theme.tone(Tone::Green).fg), "{mix_line}" }
                    }
                    Button {
                        label: theme.t("Start"),
                        icon: rsx! { Play { class: "size-4" } },
                        tone: Tone::Green,
                        disabled: ready == 0,
                        onclick: move |_| playing.set(Some(next_game)),
                    }
                }
            }

            TopTabs { tabs, active: tab }

            div { class: "px-4 pt-4 flex flex-col gap-4",
                match tab() {
                    0 => rsx! { GameGrid { on_play: move |g: Game| playing.set(Some(g)) } },
                    1 => rsx! { PracticeSpeak {} },
                    2 => rsx! {
                        Card {
                            icon: rsx! { MessageCircle { class: "size-5" } },
                            title: theme.t("Chat is coming soon"),
                            subtitle: theme.t("Talk with Giulia at the bar, using the words you know."),
                        }
                    },
                    _ => rsx! {
                        Card {
                            icon: rsx! { Music { class: "size-5" } },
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

/// The 2-column grid of games: every one playable.
#[component]
fn GameGrid(on_play: EventHandler<Game>) -> Element {
    let theme = use_theme();
    let tiles: Vec<Element> = GAMES
        .iter()
        .enumerate()
        .map(|(i, (name, what, tone, game))| {
            let game = *game;
            rsx! {
                Tile {
                    key: "{i}",
                    title: theme.t(name),
                    meta: theme.t(what),
                    icon: game_icon(game),
                    tone: *tone,
                    state: TileState::Normal,
                    onclick: move |_| on_play.call(game),
                }
            }
        })
        .collect();

    rsx! {
        div { class: "grid grid-cols-2 gap-3",
            for tile in tiles {
                {tile}
            }
        }
    }
}
