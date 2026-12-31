// src/coin_burst.rs
//! The coin celebration: whenever coins come in (a round, reading aloud,
//! selling something back…), a violet card rises over the screen and the number
//! counts up from 0, fast at first and slowing to a stop, with coins popping
//! out around it. About 2.5 seconds, then it fades. Tap to skip.
//! A lucky multiplier ("Lucky! ×3 coins") is special: it stays until you
//! tap, so there's time to take it in.
//!
//! Call `coin_burst::show(amount, "Round complete")` anywhere; `CoinBurst`,
//! mounted once in App, plays it. Several in a row add up into one.
//!
//! Coins announced on the bus (`events::AppEvent::CoinsEarned`) get their card
//! here too: `label_for` gives the card's words for the event's `why`.
//! Market sell-backs, shelf rewards and reading aloud use the bus; anything
//! still calling `show` directly will move over one step at a time
//! (ARCHITECTURE-PLAN.md).

use dioxus::prelude::*;
use icons::Coins;

use crate::components::*;

/// (coins, English label for `theme.t`) waiting to be shown.
pub static BURST: GlobalSignal<Option<(u32, &'static str)>> = Signal::global(|| None);

/// Count-up frames, and the hold and fade after them.
const FRAMES: u32 = 36;
const FRAME_MS: u64 = 55;
const HOLD_MS: u64 = 700;

/// The card's words for a `CoinsEarned { why }` on the bus.
pub fn label_for(why: &str) -> Option<&'static str> {
    match why {
        "lucky" => Some("Lucky! ×3 coins"),
        "great" => Some("Great round!"),
        "round" => Some("Round complete"),
        "sell" => Some("Sold back"),
        "shelf" => Some("Shelf complete"),
        "read_aloud" => Some("Read aloud"),
        "read_chapter" => Some("Chapter bonus"),
        // TEMPORARY: test coins from dev_tools.rs (remove before release)
        "test" => Some("Test coins"),
        _ => None,
    }
}

/// Labels that wait for a tap instead of fading by themselves.
pub fn waits_for_tap(label: &str) -> bool {
    label.starts_with("Lucky")
}

/// Celebrate `amount` coins. Adds to one already waiting or playing.
pub fn show(amount: u32, label: &'static str) {
    if amount == 0 {
        return;
    }
    // the sound: a bang first for a multiplier, then the coins tumbling in
    // as the number counts up (tings close together, slowing as it lands)
    let count_ms = FRAMES as u64 * FRAME_MS;
    let mut steps = Vec::new();
    if waits_for_tap(label) {
        steps.push((crate::sfx::Cue::Bang, 0));
        steps.push((crate::sfx::Cue::Swish, 250));
    } else {
        steps.push((crate::sfx::Cue::Swish, 0));
    }
    let mut cascade = crate::sfx::coin_cascade(count_ms);
    if let Some(first) = cascade.first_mut() {
        first.1 = 200;
    }
    steps.extend(cascade);
    steps.push((crate::sfx::Cue::Impact, 120)); // the number lands: a hit
    steps.push((crate::sfx::Cue::Coins, 0)); // and its chime
    crate::sfx::sequence(steps);
    let now: Option<(u32, &'static str)> = *BURST.peek();
    *BURST.write() = Some(match now {
        Some((n, l)) => (n + amount, l),
        None => (amount, label),
    });
}

/// How far the count has got at frame `f` of `FRAMES`: fast first, slowing
/// down at the end (ease-out).
pub fn eased(total: u32, f: u32) -> u32 {
    let t = (f as f32 / FRAMES as f32).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - t).powi(3);
    (total as f32 * ease).round() as u32
}

/// Mounted once in App, over every screen.
#[component]
pub fn CoinBurst() -> Element {
    // coins announced on the bus (events.rs) get their card here; the
    // others still call `show` directly until they move over
    crate::events::use_events(|e| {
        if let crate::events::AppEvent::CoinsEarned { amount, why } = e {
            if let Some(label) = label_for(why) {
                show(*amount, label);
            }
        }
    });
    let theme = use_theme();
    // (total, label) being shown, the frame, and whether it's fading out
    let mut playing = use_signal(|| None::<(u32, &'static str)>);
    let mut frame = use_signal(|| 0u32);
    let mut fading = use_signal(|| false);
    let mut run = use_signal(|| 0u64);

    use_effect(move || {
        let Some(next) = BURST() else { return };
        // a new total: (re)start the count from where it is
        playing.set(Some(next));
        fading.set(false);
        let my_run = *run.peek() + 1;
        run.set(my_run);
        let start = if *frame.peek() > 0 { FRAMES / 3 } else { 0 };
        frame.set(start);
        let hold = waits_for_tap(next.1);
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<u32>();
        std::thread::spawn(move || {
            for f in start..=FRAMES {
                std::thread::sleep(std::time::Duration::from_millis(FRAME_MS));
                if tx.unbounded_send(f).is_err() {
                    return;
                }
            }
            if hold {
                return; // stays until tapped
            }
            std::thread::sleep(std::time::Duration::from_millis(HOLD_MS));
            let _ = tx.unbounded_send(FRAMES + 1); // fade
            std::thread::sleep(std::time::Duration::from_millis(500));
            let _ = tx.unbounded_send(FRAMES + 2); // gone
        });
        spawn(async move {
            use futures_util::StreamExt;
            while let Some(f) = rx.next().await {
                if *run.peek() != my_run {
                    return; // a newer burst took over
                }
                if f == FRAMES + 1 {
                    fading.set(true);
                } else if f > FRAMES + 1 {
                    playing.set(None);
                    frame.set(0);
                    *BURST.write() = None;
                } else {
                    frame.set(f);
                }
            }
        });
    });

    let Some((total, label)) = playing() else { return rsx! {} };
    let shown = eased(total, frame());
    let landed = frame() >= FRAMES;
    // a deep violet card, so the gold coins and the white number stand out
    // (gold on gold blended in); a lucky multiplier gets a hot magenta glow
    let lucky = waits_for_tap(label);
    let card = format!(
        "pointer-events-auto relative rounded-3xl border-2 px-8 py-6 flex flex-col items-center gap-1 transition-all duration-500 {} {}",
        if lucky {
            "bg-gradient-to-br from-fuchsia-700 via-purple-800 to-indigo-950 border-pink-300 shadow-[0_0_50px_rgba(236,72,153,0.7)]"
        } else {
            "bg-gradient-to-br from-indigo-800 via-violet-900 to-slate-950 border-amber-300/80 shadow-[0_0_40px_rgba(139,92,246,0.6)]"
        },
        if fading() { "opacity-0 -translate-y-10 scale-90" } else if landed { "opacity-100 scale-110" } else { "opacity-100 scale-100" }
    );
    // coins popping out around the card, one more every few frames
    let sparks: Vec<(usize, String)> = (0..8)
        .filter(|i| frame() >= (*i as u32) * 3)
        .map(|i| {
            let (x, y) = [(-70, -50), (70, -55), (-90, 10), (90, 5), (-60, 60), (60, 65), (0, -80), (0, 85)][i];
            (i, format!("position:absolute; left:50%; top:50%; transform: translate({x}px, {y}px); transition: transform 0.6s ease-out;"))
        })
        .collect();
    let label_text = theme.t(label).to_string();
    let tap_hint = landed && waits_for_tap(label);
    // a card that waits catches taps anywhere; others let taps through
    let layer = if waits_for_tap(label) { "fixed inset-0 z-[80] flex items-center justify-center bg-black/50" } else { "fixed inset-0 z-[80] flex items-center justify-center pointer-events-none" };

    rsx! {
        div {
            class: layer,
            onclick: move |_| {
                playing.set(None);
                frame.set(0);
                *BURST.write() = None;
            },
            div { class: card,
                for (i , style) in sparks {
                    span {
                        key: "{i}",
                        class: "animate-bounce text-amber-300",
                        style,
                        Coins { class: "size-5" }
                    }
                }
                span { class: "animate-pulse text-amber-300 drop-shadow-[0_0_10px_rgba(251,191,36,0.8)]",
                    Coins { class: "size-12" }
                }
                span { class: "text-5xl font-extrabold tabular-nums text-white drop-shadow-[0_0_14px_rgba(251,191,36,0.75)]",
                    "+{shown}"
                }
                span { class: if lucky { "text-sm font-bold uppercase tracking-widest text-pink-200" } else { "text-sm font-semibold text-violet-200" },
                    "{label_text}"
                }
                if tap_hint {
                    span { class: "pt-2 text-[10px] font-bold uppercase tracking-[0.3em] animate-pulse text-pink-100",
                        {theme.t("Tap to continue")}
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
    fn the_count_slows_down_and_lands_exactly() {
        assert_eq!(eased(100, 0), 0);
        assert_eq!(eased(100, FRAMES), 100);
        // most of the way there by halfway, then crawling
        assert!(eased(100, FRAMES / 2) >= 85);
        assert!(eased(100, FRAMES - 3) - eased(100, FRAMES - 6) < eased(100, 6) - eased(100, 3));
        assert!(waits_for_tap("Lucky! ×3 coins"));
        assert!(!waits_for_tap("Round complete"));
    }

    #[test]
    fn bus_whys_map_to_card_labels() {
        assert_eq!(label_for("round"), Some("Round complete"));
        assert_eq!(label_for("sell"), Some("Sold back"));
        assert_eq!(label_for("shelf"), Some("Shelf complete"));
        assert_eq!(label_for("read_aloud"), Some("Read aloud"));
        assert_eq!(label_for("read_chapter"), Some("Chapter bonus"));
        assert_eq!(label_for("test"), Some("Test coins"));
        assert_eq!(label_for("something-else"), None);
    }
}