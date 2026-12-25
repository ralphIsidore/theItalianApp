use dioxus::prelude::*;

use crate::app_data::use_app_data;
use crate::components::*;

#[component]
pub fn KeyScreen() -> Element {
    let theme = use_theme();
    let data = use_app_data();

    // Read each signal once, then build the screen from these.
    let player = data.player.read().clone();
    let stats = data.stats.read().clone();
    let graduation = data.graduation.read().clone();
    let can_do = data.can_do.read().clone();
    let phrase = data.phrase_of_day.read().clone();
    let days = data.days.read().clone();

    let needed_xp = (50.0 * (player.level as f32).powf(1.3)).round();
    let xp_line = format!("{:.0} / {:.0} {}", player.xp, needed_xp, theme.t("XP"));

    rsx! {
        div { class: "flex flex-col gap-4 p-4",
            // 1. header with the coin pill
            ScreenHeader {
                title: theme.t("Key"),
                size: Size::Lg,
                trailing: rsx! {
                    Pill { label: "", value: Some(player.coins.to_string()), tone: Tone::Gold }
                },
            }

            // 2. player level
            Card { title: format!("{} {}", theme.t("Level"), player.level),
                div { class: "flex flex-col gap-2",
                    Progress {
                        shape: ProgressShape::Bar,
                        value: player.xp,
                        max: needed_xp,
                        tone: Tone::Gold,
                    }
                    div { class: "text-xs {theme.muted()}", "{xp_line}" }
                }
            }

            // 3. stats row: Voice / Reading / Ear
            div { class: "flex flex-wrap gap-2",
                for stat in stats.iter() {
                    Pill {
                        label: match stat.stat.as_str() {
                            "voice" => theme.t("Voice"),
                            "reading" => theme.t("Reading"),
                            _ => theme.t("Ear"),
                        },
                        value: Some(stat.level.to_string()),
                        tone: match stat.stat.as_str() {
                            "voice" => Tone::Coral,
                            "reading" => Tone::Blue,
                            _ => Tone::Purple,
                        },
                    }
                }
            }

            // 4. graduation (the finish line)
            Card {
                variant: CardVariant::Tinted,
                tone: Tone::Blue,
                kicker: theme.t("Graduation"),
                title: format!("{} / {}", graduation.known, graduation.target),
                Progress {
                    shape: ProgressShape::Bar,
                    value: graduation.progress(),
                    tone: Tone::Blue,
                    show_value: true,
                }
            }

            // 5. phrase of the day, only when there is one
            if let Some(p) = phrase {
                Card {
                    variant: CardVariant::Tinted,
                    tone: Tone::Green,
                    kicker: theme.t("Phrase of the day"),
                    title: p.text,
                }
            }

            // 6. "you can now", only when something is unlocked
            if !can_do.is_empty() {
                Card { title: theme.t("You can now"),
                    div { class: "flex flex-col gap-2",
                        for item in can_do.iter() {
                            div { class: "flex items-center gap-2",
                                span { "{item.label}" }
                                if item.is_new {
                                    Pill {
                                        label: theme.t("New"),
                                        tone: Tone::Green,
                                        size: Size::Sm,
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // 7. the days you showed up
            Card { title: theme.t("When you practise"), Calender {} }
        }
    }
}
