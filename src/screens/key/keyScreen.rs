use dioxus::prelude::*;
use icons::Coins;

use crate::app_data::use_app_data;
use crate::components::*;
use crate::store;

/// XP needed to finish a level (the same rule as the level bar).
fn needed_xp(level: u32) -> f32 {
    (50.0 * (level.max(1) as f32).powf(1.3)).round()
}

/// Where you were the last time the Key screen showed you: (level, xp, coins).
fn last_seen() -> Option<(u32, f32, u32)> {
    let text: String = store::read(|c| {
        c.query_row("SELECT value FROM meta WHERE key = 'key_seen'", [], |r| r.get(0))
    })?;
    let mut parts = text.split('|');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn save_seen(level: u32, xp: f32, coins: u32) {
    store::write(|tx| {
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('key_seen', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![format!("{level}|{xp}|{coins}")],
        )?;
        Ok(())
    });
}

/// Level and XP as one number: 4.25 = a quarter of the way through level 4.
fn position(level: u32, xp: f32) -> f32 {
    level as f32 + (xp / needed_xp(level)).clamp(0.0, 0.999)
}

/// Frames of the growth animation (about 2.5 s), then the coins fly.
const FRAMES: u32 = 60;
const FRAME_MS: u64 = 40;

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

    // ── watching yourself grow ──
    // since your last visit: the bar fills from where it was (slowing as it
    // lands, rolling over at each level up), then the coins you earned fly
    // up into the coin pill and it counts up.
    let start = use_hook(|| {
        let p = data.player.peek().clone();
        let seen = last_seen().unwrap_or((p.level, p.xp, p.coins));
        // remember now, so leaving early doesn't replay it
        save_seen(p.level, p.xp, p.coins);
        if p.level > seen.0 {
            crate::sfx::play(crate::sfx::Cue::Fanfare);
        }
        seen
    });
    let from = position(start.0, start.1);
    let to = position(player.level, player.xp).max(from);
    let gained_coins = player.coins.saturating_sub(start.2);
    let mut frame = use_signal(|| if to > from || gained_coins > 0 { 0u32 } else { FRAMES + 30 });
    // 0 coin not flying · 1 flying up · 2 landed
    let mut flight = use_signal(|| 0u8);
    use_hook(move || {
        if *frame.peek() > FRAMES {
            return;
        }
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<u32>();
        std::thread::spawn(move || {
            for f in 1..=FRAMES + 30 {
                std::thread::sleep(std::time::Duration::from_millis(FRAME_MS));
                if tx.unbounded_send(f).is_err() {
                    return;
                }
            }
        });
        spawn(async move {
            use futures_util::StreamExt;
            while let Some(f) = rx.next().await {
                frame.set(f);
                if f == FRAMES + 2 && gained_coins > 0 {
                    flight.set(1);
                }
                if f == FRAMES + 18 && gained_coins > 0 {
                    flight.set(2);
                }
            }
        });
    });

    // where the bar is now: ease-out from `from` to `to`
    let t = (frame() as f32 / FRAMES as f32).min(1.0);
    let ease = 1.0 - (1.0 - t).powi(3);
    let pos = from + (to - from) * ease;
    let (shown_level, shown_xp) = if frame() >= FRAMES {
        (player.level, player.xp)
    } else {
        let level = pos.floor() as u32;
        (level, (pos - level as f32) * needed_xp(level))
    };
    let leveled_up = shown_level > start.0;
    let needed = needed_xp(shown_level);
    let xp_line = format!("{:.0} / {:.0} {}", shown_xp, needed, theme.t("XP"));
    let level_title = format!("{} {}", theme.t("Level"), shown_level);
    // coins: the old count until the flying coins land, then counting up
    let landed_frames = frame().saturating_sub(FRAMES + 18).min(12);
    let shown_coins = if flight() == 2 {
        start.2 + (gained_coins as f32 * (landed_frames as f32 / 12.0)) as u32
    } else if gained_coins > 0 {
        start.2
    } else {
        player.coins
    };
    let coin_value = shown_coins.to_string();
    let coin_pill_class = if flight() == 2 && landed_frames < 12 { "scale-125 transition-transform" } else { "transition-transform" };
    let fly_class = match flight() {
        1 => "fixed top-4 right-6 z-50 scale-75 opacity-100 transition-all duration-700 ease-in",
        2 => "fixed top-4 right-6 z-50 scale-50 opacity-0 transition-all duration-300",
        _ => "fixed top-1/3 left-1/2 -translate-x-1/2 z-50 scale-110 opacity-0 transition-all duration-700",
    };
    let showing_flight = gained_coins > 0 && flight() < 2 && frame() >= FRAMES;
    let gold = theme.tone(Tone::Gold);
    let gained_line = format!("+{gained_coins}");

    rsx! {
        div { class: "flex flex-col gap-4 p-4",
            // 1. header with the coin pill (the flying coins land here)
            ScreenHeader {
                title: theme.t("Key"),
                size: Size::Lg,
                trailing: rsx! {
                    span { class: coin_pill_class,
                        Pill { label: "", value: Some(coin_value), icon: rsx! { Coins { class: "size-3.5" } }, tone: Tone::Gold }
                    }
                },
            }

            // the coins earned since last time, flying up to the pill
            if showing_flight {
                div { class: format!("{fly_class} pointer-events-none flex items-center gap-1 rounded-full px-4 py-2 shadow-xl border-2 {} {} {}", theme.surface(), gold.border, gold.fg),
                    Coins { class: "size-6" }
                    span { class: "text-2xl font-extrabold", "{gained_line}" }
                }
            }

            // 2. player level: the bar grows to where you are now
            Card { title: level_title,
                div { class: "flex flex-col gap-2",
                    Progress {
                        shape: ProgressShape::Bar,
                        value: shown_xp,
                        max: needed,
                        tone: Tone::Gold,
                    }
                    div { class: "text-xs {theme.muted()}", "{xp_line}" }
                    if leveled_up && frame() < FRAMES + 30 {
                        p { class: format!("text-sm font-extrabold animate-bounce {}", gold.fg),
                            {theme.t("Level up!")}
                        }
                    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_and_xp_make_one_position() {
        assert_eq!(position(4, 0.0), 4.0);
        let half = needed_xp(4) / 2.0;
        assert!((position(4, half) - 4.5).abs() < 0.01);
        // a level up moves past the next whole number
        assert!(position(5, 10.0) > position(4, needed_xp(4) - 1.0));
    }
}
