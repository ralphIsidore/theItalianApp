//! The end of a practice round: a little celebration. Coins pop, words that
//! moved up get named ("casa is now familiar!"), a short spoken "Ben fatto!",
//! and every few rounds a loot box to open right there.
//!
//! Used by Matching, Memory flip and Speaking. It counts the round itself
//! (`market::data::finish_round`), once, when it appears.

use dioxus::prelude::*;
use icons::{Coins, Gift, RotateCcw, Sparkles};

/// Signals in the results timeline (the XP count uses the numbers below these).
const COINS_NOW: u32 = u32::MAX - 1;
const GREAT_NOW: u32 = u32::MAX - 2;

use crate::app_data::use_app_data;
use crate::components::*;
use crate::screens::market::data::{self as market, BoxReward};
use crate::{speech, store};

/// What a loot box gave, as one line (also used by the Market).
pub fn reward_line(theme: &Theme, reward: &BoxReward) -> String {
    match reward {
        BoxReward::Coins { amount, multiplier } if *multiplier > 1 => {
            theme.t("×{m}! +{n} coins").replace("{m}", &multiplier.to_string()).replace("{n}", &amount.to_string())
        }
        BoxReward::Coins { amount, .. } => theme.t("+{n} coins: your coins back").replace("{n}", &amount.to_string()),
        BoxReward::Pack { name, .. } => theme.t("Secret pack found: {p}! It's on your Vault shelf.").replace("{p}", name),
        BoxReward::Unlock { name, category, .. } if category == "phrase_pack" => {
            theme.t("Surprise! The {p} pack is yours.").replace("{p}", name)
        }
        BoxReward::Unlock { name, .. } => theme.t("Surprise! {p} is yours. Tap Use to switch.").replace("{p}", name),
    }
}

/// The round's result screen.
///
/// ```ignore
/// RoundReward { game: theme.t("Matching"), score: fill2(theme.t("{n} of {t} right"), r, t), great: r == t,
///               coins: coins(), xp: xp(), words: learned(), on_again: move |_| restart(), on_done: move |_| on_exit.call(()) }
/// ```
#[component]
pub fn RoundReward(
    #[props(into)] game: String,
    #[props(into)] score: String,
    // a perfect or near-perfect round
    great: bool,
    coins: u32,
    xp: f32,
    // words (or phrases) that just turned familiar or mastered
    words: Vec<String>,
    on_again: EventHandler<()>,
    on_done: Option<EventHandler<()>>,
) -> Element {
    let theme = use_theme();
    let data = use_app_data();
    let mut bet_result = use_signal(|| None::<crate::shop::BetResult>);
    let score_for_bet = score.clone();
    // count the round once, and cheer
    let box_earned = use_hook(move || {
        speech::say(if great { "Fantastico!" } else { "Ben fatto!" });
        // (the sounds come one after another below, with the results)
        // a box drops at random, more likely after a great round
        let outcome = store::write(|tx| market::finish_round(tx, great)).unwrap_or_default();
        // a bet on this round (shop.rs) settles now
        let accuracy = crate::shop::accuracy_of(&score_for_bet).unwrap_or(if great { 90 } else { 60 });
        let bet = crate::shop::settle_bet(accuracy);
        bet_result.set(bet);
        // on the bus (events.rs): the round is over, and how a bet went
        let game = (*crate::shop::ROUND_GAME.peek())
            .and_then(|i| crate::screens::practice::GAMES.get(i).map(|g| g.0.to_string()))
            .unwrap_or_default();
        crate::events::emit(crate::events::AppEvent::RoundFinished { game, accuracy });
        // (how the bet went is published by shop::settle_bet itself)
        // today's practice may have grown the streak: the aura can brighten
        refresh_palette();
        (outcome.box_earned, outcome.coins, outcome.lucky)
    });
    let (box_earned, round_coins, lucky) = box_earned;

    // first a beat to see the round finish (the bar fills, ROUND COMPLETE),
    // then, one after another with a half-second breath between:
    //   1. the results swish in and the XP counts up, pip pip pip, climbing;
    //   2. the coin card: (a bang for a lucky multiplier) coins tumbling in;
    //   3. a great round: the level-up sweep and fanfare.
    let mut intro = use_signal(|| true);
    let mut xp_shown = use_signal(|| 0u32);
    let xp_total = xp.round() as u32;
    use_hook(move || {
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<u32>();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1400));
            let _ = tx.unbounded_send(u32::MAX);
            // 1. the swish, and the XP pips along with the count (28 steps × 35 ms)
            let mut sounds = vec![(crate::sfx::Cue::Swish, 0u64)];
            if xp_total > 0 {
                sounds.extend(crate::sfx::xp_ticks(980, 12, 60));
                sounds.push((crate::sfx::Cue::Impact, 1060)); // the XP lands
            }
            crate::sfx::at(sounds);
            for step in 1..=28u32 {
                std::thread::sleep(std::time::Duration::from_millis(35));
                let t = step as f32 / 28.0;
                let eased = 1.0 - (1.0 - t).powi(3);
                if tx.unbounded_send((eased * xp_total as f32).round() as u32).is_err() {
                    return;
                }
            }
            // 2. half a second, then the coins (their card plays its own sounds)
            std::thread::sleep(std::time::Duration::from_millis(500));
            if tx.unbounded_send(COINS_NOW).is_err() {
                return;
            }
            // 3. after the coins have landed: a great round levels up
            std::thread::sleep(std::time::Duration::from_millis(2600));
            let _ = tx.unbounded_send(GREAT_NOW);
        });
        spawn(async move {
            use futures_util::StreamExt;
            while let Some(v) = rx.next().await {
                if v == u32::MAX {
                    intro.set(false);
                } else if v == COINS_NOW {
                    // on the bus: the coin card listens for this (coin_burst.rs)
                    let why = if lucky { "lucky" } else if great { "great" } else { "round" };
                    crate::events::emit(crate::events::AppEvent::CoinsEarned { amount: round_coins + coins, why });
                } else if v == GREAT_NOW {
                    if great {
                        crate::sfx::sequence(vec![(crate::sfx::Cue::LevelUp, 0), (crate::sfx::Cue::Fanfare, 650)]);
                    }
                } else {
                    xp_shown.set(v);
                }
            }
        });
    });
    let mut opened = use_signal(|| None::<String>);
    let waiting = store::read(|c| Ok(market::boxes_waiting(c))).unwrap_or(0);

    let headline = if great { theme.t("Amazing!") } else { theme.t("Well done!") };
    let xp_line = format!("+{}", xp_shown());
    let coins_line = format!("+{}", coins + round_coins);
    let box_title = if box_earned { theme.t("You earned a loot box!") } else { theme.t("Loot boxes") };
    let box_line = if waiting > 0 {
        theme.t("{n} waiting to be opened").replace("{n}", &waiting.to_string())
    } else {
        theme.t("Boxes drop at random after rounds. Great rounds make them likelier.").to_string()
    };

    let box_variant = if box_earned { CardVariant::Tinted } else { CardVariant::Plain };
    let open = move |_: MouseEvent| {
        if let Some(Some(reward)) = store::write(market::open_earned_box) {
            crate::loot_reveal::show_reward(&reward);
            opened.set(Some(reward_line(&theme, &reward)));
            refresh_palette();
            data.refresh_after_practice();
        }
    };

    let bet_line = bet_result().map(|r| match r {
        crate::shop::BetResult::Won(c) => theme.t("PERFECT! Bet won: +{c} coins").replace("{c}", &c.to_string()),
        crate::shop::BetResult::Returned(c) => theme.t("Bet safe: your {c} coins are back").replace("{c}", &c.to_string()),
        crate::shop::BetResult::Lost(c) => theme.t("Bet lost: {c} coins gone. Next time!").replace("{c}", &c.to_string()),
    });
    let (since, pity) = store::read(|c| Ok(market::box_meter(c))).unwrap_or((0, 22));
    let meter_line = format!("{since}/{pity}");
    let meter_style = format!("width: {}%", (since as f64 / pity.max(1) as f64 * 100.0).min(100.0));

    if intro() {
        let splash_title = if great { theme.t("PERFECT ROUND") } else { theme.t("ROUND COMPLETE") };
        return rsx! {
            style { {REWARD_CSS} }
            div { class: format!("min-h-full flex flex-col items-center justify-center gap-6 px-8 {} {}", theme.bg(), theme.text()),
                div { class: "rw-burst", Sparkles { class: "size-16 text-amber-300" } }
                h2 { class: "rw-title text-3xl font-black tracking-[0.2em] text-center", "{splash_title}" }
                div { class: format!("w-full h-5 rounded-full overflow-hidden {}", theme.track()),
                    div { class: "rw-fill h-full rounded-full bg-gradient-to-r from-emerald-400 via-amber-300 to-amber-400" }
                }
                p { class: format!("rw-score text-lg font-bold {}", theme.muted()), "{score}" }
            }
        };
    }

    rsx! {
        style { {REWARD_CSS} }
        div { class: format!("rw-rise min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader {
                title: theme.t("Round done"),
                kicker: game,
                size: Size::Sm,
                on_back: move |_| match on_done {
                    Some(done) => done.call(()),
                    None => on_again.call(()),
                },
            }
            div { class: "px-4 pt-2 flex flex-col gap-4",
                // the cheer
                div { class: "flex flex-col items-center gap-2 py-4 text-center",
                    span { class: format!("animate-pulse {}", theme.tone(Tone::Gold).fg), Sparkles { class: "size-10" } }
                    h2 { class: "text-3xl font-extrabold", "{headline}" }
                    p { class: format!("text-sm {}", theme.muted()), "{score}" }
                    div { class: "grid grid-cols-2 gap-3 w-full mt-3",
                        div { class: "rw-tile flex flex-col items-center gap-1 rounded-2xl py-4 border border-sky-400/40 bg-sky-500/10",
                            span { class: "text-4xl font-black tabular-nums text-sky-300", "{xp_line}" }
                            span { class: "text-xs font-bold tracking-widest text-sky-200/80", "XP" }
                        }
                        div { class: "rw-tile rw-tile2 flex flex-col items-center gap-1 rounded-2xl py-4 border border-amber-400/40 bg-amber-500/10",
                            span { class: "flex items-center gap-2 text-4xl font-black tabular-nums text-amber-300",
                                Coins { class: "size-7" }
                                "{coins_line}"
                            }
                            span { class: "text-xs font-bold tracking-widest text-amber-200/80", {theme.t("COINS")} }
                        }
                    }
                }

                // the bet on this round
                if let Some(line) = bet_line {
                    p { class: "rw-rise text-center font-bold text-amber-300", "{line}" }
                }
                // the box meter: how close the next sure box is
                div { class: "flex flex-col gap-1",
                    div { class: format!("flex justify-between text-xs {}", theme.muted()),
                        span { {theme.t("Next sure box")} }
                        span { "{meter_line}" }
                    }
                    div { class: format!("h-2 rounded-full overflow-hidden {}", theme.track()),
                        div { class: "h-full rounded-full bg-gradient-to-r from-rose-400 to-amber-300 transition-all duration-700", style: meter_style }
                    }
                }

                // words that moved up
                if !words.is_empty() {
                    Card {
                        tone: Tone::Green,
                        variant: CardVariant::Tinted,
                        kicker: theme.t("Moved up"),
                        title: theme.t("These are now familiar"),
                        div { class: "flex flex-wrap gap-2 mt-3",
                            for word in words {
                                Pill { label: word, tone: Tone::Green }
                            }
                        }
                    }
                }

                // loot box: open it right here
                Card {
                    tone: Tone::Coral,
                    variant: box_variant,
                    icon: rsx! { Gift { class: "size-5" } },
                    title: box_title,
                    subtitle: box_line,
                    if let Some(line) = opened() {
                        p { class: "mt-3 font-bold text-lg", "{line}" }
                    } else if waiting > 0 {
                        div { class: "mt-3",
                            Button {
                                label: theme.t("Open it"),
                                icon: rsx! { Gift { class: "size-4" } },
                                tone: Tone::Coral,
                                full_width: true,
                                onclick: open,
                            }
                        }
                    }
                }

                Button {
                    label: theme.t("Play again"),
                    icon: rsx! { RotateCcw { class: "size-4" } },
                    full_width: true,
                    onclick: move |_| on_again.call(()),
                }
                if let Some(done) = on_done {
                    Button {
                        label: theme.t("Done"),
                        variant: ButtonVariant::Outline,
                        full_width: true,
                        onclick: move |_| done.call(()),
                    }
                }
            }
        }
    }
}

const REWARD_CSS: &str = r#"
.rw-burst { animation: rw-burst 0.7s cubic-bezier(.2,1.6,.4,1) both; filter: drop-shadow(0 0 18px rgba(252,211,77,0.8)); }
@keyframes rw-burst { 0% { transform: scale(0) rotate(-90deg); opacity: 0; } 100% { transform: scale(1) rotate(0); opacity: 1; } }
.rw-title { animation: rw-title 0.6s 0.15s ease-out both; text-shadow: 0 0 18px rgba(252,211,77,0.55); }
@keyframes rw-title { 0% { letter-spacing: 0.6em; opacity: 0; filter: blur(6px); } 100% { letter-spacing: 0.2em; opacity: 1; filter: blur(0); } }
.rw-fill { width: 0; animation: rw-fill 0.9s 0.2s cubic-bezier(.3,.9,.3,1) forwards; box-shadow: 0 0 20px rgba(252,211,77,0.7); }
@keyframes rw-fill { from { width: 85%; } to { width: 100%; } }
.rw-score { animation: rw-up 0.5s 0.6s ease-out both; }
.rw-rise { animation: rw-up 0.45s ease-out both; }
.rw-tile { animation: rw-pop 0.5s 0.15s cubic-bezier(.2,1.6,.4,1) both; }
.rw-tile2 { animation-delay: 0.3s; }
@keyframes rw-up { from { transform: translateY(18px); opacity: 0; } to { transform: none; opacity: 1; } }
@keyframes rw-pop { 0% { transform: scale(0.6); opacity: 0; } 100% { transform: scale(1); opacity: 1; } }
"#;
