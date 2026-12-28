//! The end of a practice round: a little celebration. Coins pop, words that
//! moved up get named ("casa is now familiar!"), a short spoken "Ben fatto!",
//! and every few rounds a loot box to open right there.
//!
//! Used by Matching, Memory flip and Speaking. It counts the round itself
//! (`market::data::finish_round`), once, when it appears.

use dioxus::prelude::*;
use icons::{Coins, Gift, RotateCcw, Sparkles};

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
    // count the round once, and cheer
    let box_earned = use_hook(move || {
        speech::say(if great { "Fantastico!" } else { "Ben fatto!" });
        let earned = store::write(market::finish_round).unwrap_or(false);
        // today's practice may have grown the streak: the aura can brighten
        refresh_palette();
        earned
    });
    let mut opened = use_signal(|| None::<String>);
    let waiting = store::read(|c| Ok(market::boxes_waiting(c))).unwrap_or(0);
    let to_next = store::read(|c| Ok(market::rounds_to_next_box(c))).unwrap_or(3);

    let headline = if great { theme.t("Amazing!") } else { theme.t("Well done!") };
    let xp_line = format!("+{} XP", xp.round() as u32);
    let coins_line = format!("+{}", coins);
    let box_title = if box_earned { theme.t("You earned a loot box!") } else { theme.t("Loot boxes") };
    let box_line = if waiting > 0 {
        theme.t("{n} waiting to be opened").replace("{n}", &waiting.to_string())
    } else {
        theme.t("Next free box in {n} rounds").replace("{n}", &to_next.to_string())
    };

    let box_variant = if box_earned { CardVariant::Tinted } else { CardVariant::Plain };
    let open = move |_: MouseEvent| {
        if let Some(Some(reward)) = store::write(market::open_earned_box) {
            opened.set(Some(reward_line(&theme, &reward)));
            refresh_palette();
            data.refresh_after_practice();
        }
    };

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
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
                    span { class: format!("animate-pulse {}", theme.tone(Tone::Gold).fg),
                        Sparkles { class: "size-10" }
                    }
                    h2 { class: "text-3xl font-extrabold", "{headline}" }
                    p { class: format!("text-sm {}", theme.muted()), "{score}" }
                    div { class: "flex items-center gap-3 mt-2",
                        if coins > 0 {
                            span { class: "animate-bounce",
                                Pill {
                                    label: "",
                                    value: coins_line,
                                    icon: rsx! {
                                        Coins { class: "size-4" }
                                    },
                                    tone: Tone::Gold,
                                    size: Size::Lg,
                                }
                            }
                        }
                        Pill {
                            label: "",
                            value: xp_line,
                            tone: Tone::Blue,
                            size: Size::Lg,
                        }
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
                    icon: rsx! {
                        Gift { class: "size-5" }
                    },
                    title: box_title,
                    subtitle: box_line,
                    if let Some(line) = opened() {
                        p { class: "mt-3 font-bold text-lg", "{line}" }
                    } else if waiting > 0 {
                        div { class: "mt-3",
                            Button {
                                label: theme.t("Open it"),
                                icon: rsx! {
                                    Gift { class: "size-4" }
                                },
                                tone: Tone::Coral,
                                full_width: true,
                                onclick: open,
                            }
                        }
                    }
                }

                Button {
                    label: theme.t("Play again"),
                    icon: rsx! {
                        RotateCcw { class: "size-4" }
                    },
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
