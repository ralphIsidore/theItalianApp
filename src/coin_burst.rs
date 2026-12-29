//! The coin celebration: whenever coins come in (a round, reading aloud,
//! selling something back…), a gold card rises over the screen and the number
//! counts up from 0, fast at first and slowing to a stop, with coins popping
//! out around it. About 2.5 seconds, then it fades. Tap to skip.
//! A lucky multiplier ("Lucky! ×3 coins") is special: it stays until you
//! tap, so there's time to take it in.
//!
//! Call `coin_burst::show(amount, "Round complete")` anywhere; `CoinBurst`,
//! mounted once in App, plays it. Several in a row add up into one.

use dioxus::prelude::*;
use icons::Coins;

use crate::components::*;

/// (coins, English label for `theme.t`) waiting to be shown.
pub static BURST: GlobalSignal<Option<(u32, &'static str)>> = Signal::global(|| None);

/// Count-up frames, and the hold and fade after them.
const FRAMES: u32 = 36;
const FRAME_MS: u64 = 55;
const HOLD_MS: u64 = 700;

/// Labels that wait for a tap instead of fading by themselves.
pub fn waits_for_tap(label: &str) -> bool {
    label.starts_with("Lucky")
}

/// Celebrate `amount` coins. Adds to one already waiting or playing.
pub fn show(amount: u32, label: &'static str) {
    if amount == 0 {
        return;
    }
    crate::sfx::play(crate::sfx::Cue::Coins);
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
    let gold = theme.tone(Tone::Gold);
    let landed = frame() >= FRAMES;
    let card = format!(
        "pointer-events-auto relative rounded-3xl border-2 shadow-2xl px-8 py-6 flex flex-col items-center gap-1 transition-all duration-500 {} {} {}",
        theme.surface(),
        gold.border,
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
                    span { key: "{i}", class: format!("animate-bounce {}", gold.fg), style: style, Coins { class: "size-5" } }
                }
                span { class: format!("animate-pulse {}", gold.fg), Coins { class: "size-12" } }
                span { class: format!("text-5xl font-extrabold tabular-nums {}", gold.fg), "+{shown}" }
                span { class: format!("text-sm {}", theme.muted()), "{label_text}" }
                if tap_hint {
                    span { class: format!("pt-2 text-[10px] font-bold uppercase tracking-[0.3em] animate-pulse {}", gold.fg), {theme.t("Tap to continue")} }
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
}
