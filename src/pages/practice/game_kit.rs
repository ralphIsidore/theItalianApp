//! Shared pieces for the practice games: fresh randomness each round,
//! shuffling, saving an answer through the mastery loop, and the running
//! totals the reward screen shows.

use dioxus::prelude::*;

use crate::components::*;
use crate::progress::{self, Answer, AnswerResult, Track};
use crate::screens::practice::data::Game;
use crate::store;

/// A new seed every round.
pub fn round_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(7)
}

/// splitmix64: a small random step.
pub fn next_random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Fisher–Yates.
pub fn shuffle<T>(items: &mut [T], state: &mut u64) {
    for i in (1..items.len()).rev() {
        let j = (next_random(state) % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
}

/// Shuffle until the order differs from the original (when it can).
pub fn shuffled_differently<T: Clone + PartialEq>(items: &[T], state: &mut u64) -> Vec<T> {
    let mut out = items.to_vec();
    for _ in 0..8 {
        shuffle(&mut out, state);
        if out != items || items.len() < 2 {
            break;
        }
    }
    out
}

/// The bar along the top of a round: fills as you answer (the last answer
/// fills it all the way), glows when full, and pops the XP you've earned.
///
/// ```ignore
/// RoundBar { done: index() + answered as usize, total, tone: Tone::Green, xp: (totals.xp)() }
/// ```
#[component]
pub fn RoundBar(done: usize, total: usize, tone: Tone, xp: f32) -> Element {
    let theme = use_theme();
    let pct = if total > 0 { (done as f32 / total as f32 * 100.0).clamp(0.0, 100.0) } else { 0.0 };
    let full = total > 0 && done >= total;
    let xp_now = xp.round() as u32;
    let fill_class = format!("rb-fill relative h-full rounded-full {} {}", theme.tone(tone).fill, if full { "rb-full" } else { "" });
    let track_class = format!("relative flex-1 h-4 rounded-full overflow-hidden {}", theme.track());
    let fill_style = format!("width: {pct}%");
    rsx! {
        style { {ROUND_BAR_CSS} }
        div { class: "flex items-center gap-3",
            div { class: track_class,
                div { class: fill_class, style: fill_style,
                    div { class: "rb-shine" }
                }
            }
            span { class: "text-xs font-bold tabular-nums", "{done}/{total}" }
            // keyed by the amount, so it pops each time it grows
            for amount in [xp_now] {
                span {
                    key: "{amount}",
                    class: "rb-xp px-2.5 py-1 rounded-full text-xs font-extrabold tabular-nums bg-sky-500/20 text-sky-300 border border-sky-400/40",
                    "+{amount} XP"
                }
            }
        }
    }
}

const ROUND_BAR_CSS: &str = r#"
.rb-fill { transition: width 0.6s cubic-bezier(.2,.9,.3,1.25); box-shadow: 0 0 14px rgba(255,255,255,0.25); }
.rb-shine { position: absolute; inset: 0; background: linear-gradient(90deg, transparent, rgba(255,255,255,0.45), transparent); animation: rb-shine 1.8s infinite; }
@keyframes rb-shine { from { transform: translateX(-100%); } to { transform: translateX(100%); } }
.rb-full { animation: rb-glow 0.9s ease-out; box-shadow: 0 0 22px rgba(255,215,90,0.8); }
@keyframes rb-glow { 0% { filter: brightness(1); } 40% { filter: brightness(2); } 100% { filter: brightness(1.15); } }
.rb-xp { display: inline-block; animation: rb-pop 0.45s cubic-bezier(.2,1.7,.4,1); }
@keyframes rb-pop { 0% { transform: scale(1.6); } 100% { transform: scale(1); } }
"#;

/// What a round has earned so far, for the reward screen.
#[derive(Clone, Copy)]
pub struct Totals {
    pub right: Signal<u32>,
    pub xp: Signal<f32>,
    pub coins: Signal<u32>,
    pub learned: Signal<Vec<String>>,
}

pub fn use_totals() -> Totals {
    Totals {
        right: use_signal(|| 0u32),
        xp: use_signal(|| 0.0f32),
        coins: use_signal(|| 0u32),
        learned: use_signal(Vec::<String>::new),
    }
}

impl Totals {
    pub fn reset(&mut self) {
        self.right.set(0);
        self.xp.set(0.0);
        self.coins.set(0);
        self.learned.set(Vec::new());
    }

    /// Save one answer for a word (XP, coins, status) and count it.
    /// `shown` is the word as it should appear if it just turned familiar.
    pub fn answer(&mut self, game: Game, term_id: &str, shown: &str, is_new: bool, correct: bool, track: Track) {
        let answer = Answer {
            term_id: term_id.to_string(),
            activity: game.activity().to_string(),
            track,
            result: if correct { AnswerResult::Correct } else { AnswerResult::Incorrect },
            was_new: is_new,
            response_ms: None,
        };
        if let Some(outcome) = store::write(|tx| progress::record_answer(tx, &answer)) {
            self.xp.set((self.xp)() + outcome.xp_added);
            self.coins.set((self.coins)() + outcome.coins_added);
            for (term, status) in outcome.status_changes {
                if status == "familiar" && term == term_id {
                    self.learned.write().push(shown.to_string());
                }
            }
        }
        if correct {
            self.right.set((self.right)() + 1);
        }
        crate::sfx::play(if correct { crate::sfx::Cue::Correct } else { crate::sfx::Cue::Wrong });
    }

    /// Count a right answer that isn't about one word (story order).
    pub fn right_once(&mut self) {
        self.right.set((self.right)() + 1);
        crate::sfx::play(crate::sfx::Cue::Correct);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shuffles_change_the_order() {
        let items: Vec<u32> = (0..5).collect();
        let mut state = 42;
        for _ in 0..20 {
            assert_ne!(shuffled_differently(&items, &mut state), items);
        }
    }
}
