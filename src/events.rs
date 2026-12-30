//! The event bus (architecture step 1, started 29 Dec).
//!
//! Something happens once, in one place: it's published here with `emit`.
//! Anything that wants to react (a sound, the coin card, a toast, Home's
//! animation, quests later) listens with `use_events`, without the two
//! knowing about each other. Adding a screen or an effect then touches only
//! that screen or effect.
//!
//! Migration plan (ARCHITECTURE-PLAN.md): the bus sits next to the old
//! direct calls. Each step moves one kind of call onto it, gets tested on
//! the phone, and only then is the old call removed.
//!
//! Rules:
//! - publish facts, not commands: `CoinsEarned`, not `ShowCoinCard`;
//! - the code that causes the fact publishes it, once (the wallet publishes
//!   coins, progress publishes XP and tiers…);
//! - events carry plain data (numbers, strings, ids), never signals;
//! - `emit` works from anywhere, background threads too (a Whisper job, a
//!   refund after a failed song): events wait in a small queue and
//!   `EventPump` (mounted once in App) hands them to the listeners about
//!   ten times a second, on the app's own thread.

use dioxus::prelude::*;

/// Things that happen in the app. Add new kinds freely; never change the
/// meaning of an existing one (add a new kind instead).
#[derive(Clone, PartialEq, Debug)]
pub enum AppEvent {
    /// coins came in: how many, and why ("round", "lucky", "shelf", "sell"…)
    CoinsEarned { amount: u32, why: &'static str },
    /// coins went out: how many, and on what
    CoinsSpent { amount: u32, what: &'static str },
    XpGained { amount: u32 },
    LevelUp { level: u32 },
    /// a word moved up or down the ladder (new, seen, familiar, mastered…)
    WordStatusChanged { term: String, from: String, to: String },
    /// a Vault shelf tier turned gold
    TierComplete { shelf: String, tier: u32 },
    /// a loot box was earned: where from
    BoxEarned { source: &'static str },
    /// a practice round ended: which game (its name in the Practice list) and how well
    RoundFinished { game: String, accuracy: u32 },
    /// a bet settled: won, returned or lost, and the coins that came back
    BetSettled { outcome: &'static str, coins: u32 },
    SongLiked { id: String, liked: bool },
    /// watch time unlocked for a video
    VideoUnlocked { id: String, minute: u32 },
    /// an episode got new subtitle lines (Whisper or Stream)
    SubtitlesWritten { video: String, lines: usize },
}

/// The recent events, numbered in order. Kept short: listeners only ever
/// look at what's new since they last looked.
static LOG: GlobalSignal<Vec<(u64, AppEvent)>> = Signal::global(Vec::new);
const KEEP: usize = 200;

/// Events waiting for the pump (safe to add to from any thread).
static PENDING: std::sync::Mutex<Vec<AppEvent>> = std::sync::Mutex::new(Vec::new());

/// Publish an event (from anywhere).
pub fn emit(event: AppEvent) {
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).push(event);
}

/// Mounted once in App: moves waiting events to the listeners.
#[component]
pub fn EventPump() -> Element {
    use_hook(|| {
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<()>();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if tx.unbounded_send(()).is_err() {
                break;
            }
        });
        spawn(async move {
            use futures_util::StreamExt;
            while rx.next().await.is_some() {
                let waiting = std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner()));
                for e in waiting {
                    publish(e);
                }
            }
        });
    });
    rsx! {}
}

fn publish(event: AppEvent) {
    let mut log = LOG.write();
    let next = log.last().map(|(n, _)| n + 1).unwrap_or(1);
    log.push((next, event));
    let extra = log.len().saturating_sub(KEEP);
    if extra > 0 {
        log.drain(..extra);
    }
}

/// The events after number `seen`, and the newest number.
pub fn since(log: &[(u64, AppEvent)], seen: u64) -> (Vec<AppEvent>, u64) {
    let newest = log.last().map(|(n, _)| *n).unwrap_or(seen);
    (log.iter().filter(|(n, _)| *n > seen).map(|(_, e)| e.clone()).collect(), newest.max(seen))
}

/// Listen: `on_event` runs once for each event published after this
/// component appeared (not for older ones).
///
/// ```ignore
/// events::use_events(move |e| {
///     if let AppEvent::CoinsEarned { amount, .. } = e { /* … */ }
/// });
/// ```
pub fn use_events(mut on_event: impl FnMut(&AppEvent) + 'static) {
    let mut seen = use_signal(|| LOG.peek().last().map(|(n, _)| *n).unwrap_or(0));
    use_effect(move || {
        let log = LOG(); // reading it here makes this run again on each new event
        let (new, newest) = since(&log, *seen.peek());
        if newest != *seen.peek() {
            seen.set(newest);
        }
        for e in &new {
            on_event(e);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listeners_see_only_new_events() {
        let log = vec![
            (1, AppEvent::XpGained { amount: 5 }),
            (2, AppEvent::CoinsEarned { amount: 10, why: "round" }),
            (3, AppEvent::LevelUp { level: 4 }),
        ];
        let (new, newest) = since(&log, 1);
        assert_eq!(new.len(), 2);
        assert_eq!(newest, 3);
        assert_eq!(new[1], AppEvent::LevelUp { level: 4 });
        let (none, newest) = since(&log, 3);
        assert!(none.is_empty());
        assert_eq!(newest, 3);
        let (none, newest) = since(&[], 7);
        assert!(none.is_empty());
        assert_eq!(newest, 7);
    }
}
