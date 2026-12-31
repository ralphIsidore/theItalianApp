// src/screens/practice/practiceScreen.rs
//! The Practice tab: the next round at a glance, then games, pronunciation,
//! chat, singing and speak. Matching is playable now; the other games show as coming.
//! All text is English here; the Italian comes from data/strings/it.json.

use dioxus::prelude::*;
use icons::{Ban, Blocks, Check, Ear, Flame, Gamepad2, Headphones, Layers, Link2, ListOrdered, MessageCircle, Mic, Music, Pencil, Play};

use super::data::{self, Game, SessionMix};
use crate::app_data::use_app_data;
use crate::components::*;
use crate::pages::*; // MatchGame, MemoryGame, PracticeSpeak, SpeakPage
use crate::store;

/// Put numbers into a translated line such as "{l} learning · {n} new · about {m} min".
fn fill3(template: &str, l: u32, n: u32, m: u32) -> String {
    template
        .replace("{l}", &l.to_string())
        .replace("{n}", &n.to_string())
        .replace("{m}", &m.to_string())
}

/// The games on the Games tab: (name, what it trains, tone, game).
pub const GAMES: [(&str, &str, Tone, Game); 7] = [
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
        Game::Matching => rsx! {
            Link2 { class: "size-5" }
        },
        Game::Listening => rsx! {
            Ear { class: "size-5" }
        },
        Game::Build => rsx! {
            Blocks { class: "size-5" }
        },
        Game::Gap => rsx! {
            Pencil { class: "size-5" }
        },
        Game::OddOne => rsx! {
            Ban { class: "size-5" }
        },
        Game::StoryOrder => rsx! {
            ListOrdered { class: "size-5" }
        },
        Game::Memory => rsx! {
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
    // the roulette spinning towards this game (its place in GAMES)
    let mut spinning = use_signal(|| None::<usize>);
    let mut bet_tick = use_signal(|| 0u32);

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
        Some(Game::Listening) => return rsx! {
            ListenGame { on_exit: exit }
        },
        Some(Game::Build) => return rsx! {
            BuildGame { on_exit: exit }
        },
        Some(Game::Gap) => return rsx! {
            GapGame { on_exit: exit }
        },
        Some(Game::OddOne) => return rsx! {
            OddGame { on_exit: exit }
        },
        Some(Game::StoryOrder) => return rsx! {
            StoryOrderGame { on_exit: exit }
        },
        None => {}
    }

    // a roulette bet riding: it waits on its game. Every game stays open;
    // only a round of the roulette's game settles the bet (shop::ROUND_GAME).
    let _ = bet_tick();
    let roulette = store::read(|c| Ok(crate::shop::bet_game(c))).flatten().filter(|i| *i < GAMES.len());
    let roulette_name = roulette.map(|i| theme.t(GAMES[i].0).to_string());
    let mut start_game = move |g: Game| {
        *crate::shop::ROUND_GAME.write() = GAMES.iter().position(|x| x.3 == g);
        playing.set(Some(g));
    };

    if let Some(target) = spinning() {
        return rsx! {
            RouletteSpin {
                target,
                on_done: move |_| {
                    spinning.set(None);
                    *crate::shop::ROUND_GAME.write() = Some(target);
                    playing.set(Some(GAMES[target].3));
                },
            }
        };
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

    // the tab bar: an icon and a translated label for each
    let tabs = vec![
        Tab::new("Games", || rsx! { Gamepad2 { class: "size-5" } }),
        Tab::new("Pronounce", || rsx! { Mic { class: "size-5" } }),
        Tab::new("Chat", || rsx! { MessageCircle { class: "size-5" } }),
        Tab::new("Sing", || rsx! { Music { class: "size-5" } }),
Tab::new("Speak", || rsx! { SpeakIcon { class: "size-5" } }),
    ];

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader { title: theme.t("Practice"), size: Size::Lg }

            div { class: "px-4 pb-4",
                div { class: card_class,
                    div { class: "flex-1 min-w-0",
                        div { class: "text-2xl font-extrabold", "{ready_line}" }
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
                        onclick: move |_| start_game(next_game),
                    }
                }
            }

            div { class: "px-4 pb-4",
                crate::shop::BetCard {
                    game_name: roulette_name,
                    on_roulette: move |stake: u32| {
                        let pick = crate::shop::spin(GAMES.len());
                        if crate::shop::place_bet(stake, crate::shop::BetKind::Roulette, Some(pick)) {
                            spinning.set(Some(pick));
                        } else {
                            *bet_tick.write() += 1;
                        }
                    },
                    on_play: move |_| {
                        if let Some(i) = roulette {
                            start_game(GAMES[i].3);
                        }
                    },
                }
            }

            TopTabs { tabs, active: tab }

            div { class: "px-4 pt-4 flex flex-col gap-4",
                match tab() {
                    0 => rsx! {
                        GameGrid { on_play: move |g: Game| start_game(g) }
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
                    3 => rsx! {
                        Card {
                            icon: rsx! {
                                Music { class: "size-5" }
                            },
                            title: theme.t("Singing is coming soon"),
                            subtitle: theme.t("Sing along to songs built from your words."),
                        }
                    },
                    _ => rsx! {
                        SpeakPage {}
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

/// The roulette: the games light up one after another, slowing down, and
/// stop on the one you'll play (`target`, its place in GAMES). Then it starts.
#[component]
fn RouletteSpin(target: usize, on_done: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut lit = use_signal(|| 0usize);
    let mut landed = use_signal(|| false);
    use_hook(move || {
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<usize>();
        std::thread::spawn(move || {
            // three laps, then on to the target; each step a little slower
            let steps = GAMES.len() * 3 + target;
            for step in 0..=steps {
                let t = step as f32 / steps.max(1) as f32;
                let wait = 45.0 + 380.0 * t * t * t;
                std::thread::sleep(std::time::Duration::from_millis(wait as u64));
                if tx.unbounded_send(step % GAMES.len()).is_err() {
                    return;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1300));
            let _ = tx.unbounded_send(usize::MAX);
        });
        spawn(async move {
            use futures_util::StreamExt;
            let mut count = 0usize;
            let steps = GAMES.len() * 3 + target;
            while let Some(i) = rx.next().await {
                if i == usize::MAX {
                    on_done.call(());
                    break;
                }
                lit.set(i);
                count += 1;
                // the last few clicks are heard
                if count + 6 > steps {
                    crate::sfx::play(crate::sfx::Cue::Tap);
                }
                if count > steps {
                    landed.set(true);
                    crate::sfx::sequence(vec![(crate::sfx::Cue::Impact, 0), (crate::sfx::Cue::Reveal, 80)]);
                }
            }
        });
    });

    let name = theme.t(GAMES[target].0).to_string();
    let landed_line = theme.t("{g}! A perfect round pays {x}×.").replace("{g}", &name).replace("{x}", &crate::shop::payout_text(crate::shop::BetKind::Roulette));
    let tiles: Vec<Element> = GAMES
        .iter()
        .enumerate()
        .map(|(i, (title, _, tone, game))| {
            let on = lit() == i;
            let big = on && landed();
            let t = theme.tone(*tone);
            let class = if big {
                format!("rounded-2xl p-3 flex items-center gap-2 border-2 border-amber-300 scale-110 shadow-[0_0_30px_rgba(251,191,36,0.7)] transition-all duration-300 {} {}", t.wash, t.fg)
            } else if on {
                format!("rounded-2xl p-3 flex items-center gap-2 border-2 border-amber-400 scale-105 transition-all duration-75 {} {}", t.wash, t.fg)
            } else {
                format!("rounded-2xl p-3 flex items-center gap-2 border opacity-40 transition-all duration-150 {}", theme.line())
            };
            rsx! {
                div { key: "{i}", class,
                    {game_icon(*game)}
                    span { class: "text-sm font-bold", {theme.t(title)} }
                }
            }
        })
        .collect();

    rsx! {
        div {
            class: format!(
                "fixed inset-0 z-50 flex flex-col items-center justify-center gap-5 p-6 {} {}",
                theme.bg(),
                theme.text(),
            ),
            div { class: "flex items-center gap-2 text-amber-400",
                Flame { class: "size-6" }
                span { class: "text-xs font-bold tracking-widest uppercase", {theme.t("Roulette")} }
            }
            div { class: "grid grid-cols-2 gap-3 w-full max-w-sm",
                for tile in tiles {
                    {tile}
                }
            }
            if landed() {
                p { class: "text-xl font-extrabold text-center animate-bounce", "{landed_line}" }
            } else {
                p { class: format!("text-sm {}", theme.muted()),
                    {theme.t("The roulette picks your game…")}
                }
            }
        }
    }
}