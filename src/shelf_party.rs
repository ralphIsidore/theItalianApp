// src/shelf_party.rs
//! The shelf celebration: when a Vault tier turns gold, wherever you are.
//!
//! Styled like a game's level-up: the screen goes dark, a beam of light drops,
//! shockwaves ring out with a short screen shake, sparks rise, and a glowing
//! "system" panel powers on: TIER COMPLETE, the shelf, the coins and box.
//! The coins then count up (announced on the bus, the coin card listens), and
//! the next tier's panel rises in as a fanned-out stack: NEW SHELF UNLOCKED.
//! With an impact sound and a long buzz (sfx.rs).
//!
//! progress::settle_shelves calls `queue` (inside its transaction); the
//! `ShelfParty` component, mounted once in App, checks for queued ones every
//! second or so and plays them one at a time. It stays on screen until you
//! tap, so there's time to take it in: a tap during the build-up shows
//! everything at once, the next tap closes it.

use dioxus::prelude::*;
use icons::{Gift, Library};
use rusqlite::{params, OptionalExtension, Result, Transaction};
use serde_json::{json, Value};

use crate::components::*;
use crate::store;

/// One celebration to play.
#[derive(Clone, PartialEq, Debug)]
pub struct Party {
    pub theme: String,
    pub tier: u32,
    pub coins: u32,
    pub boxes: u32,
    /// the tier that just opened, if there is one
    pub next_tier: Option<u32>,
}

/// Remember a gold tier for the celebration. Call after the next tier opens
/// (or before: it looks the next tier up itself).
pub fn queue(tx: &Transaction, shelf_id: &str, coins: u32, boxes: u32) -> Result<()> {
    let Some((theme, theme_id, tier)): Option<(String, String, i64)> = tx
        .query_row(
            "SELECT th.name, th.id, s.tier FROM shelves s JOIN shelf_themes th ON th.id = s.theme_id WHERE s.id = ?1",
            params![shelf_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
    else {
        return Ok(());
    };
    let next: Option<i64> = tx
        .query_row("SELECT tier FROM shelves WHERE theme_id = ?1 AND tier = ?2", params![theme_id, tier + 1], |r| r.get(0))
        .optional()?;
    let mut list = load(tx);
    list.push(json!({ "theme": theme, "tier": tier, "coins": coins, "boxes": boxes, "next": next }));
    save(tx, &list)
}

fn load(conn: &rusqlite::Connection) -> Vec<Value> {
    conn.query_row("SELECT value FROM meta WHERE key = 'shelf_parties'", [], |r| r.get::<_, String>(0))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

fn save(tx: &Transaction, list: &[Value]) -> Result<()> {
    tx.execute(
        "INSERT INTO meta (key, value) VALUES ('shelf_parties', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![serde_json::to_string(list).unwrap_or_else(|_| "[]".into())],
    )?;
    Ok(())
}

/// Take the next celebration off the queue.
pub fn next_party() -> Option<Party> {
    store::write(|tx| {
        let mut list = load(tx);
        if list.is_empty() {
            return Ok(None);
        }
        let v = list.remove(0);
        save(tx, &list)?;
        Ok(Some(Party {
            theme: v["theme"].as_str().unwrap_or("").to_string(),
            tier: v["tier"].as_u64().unwrap_or(1) as u32,
            coins: v["coins"].as_u64().unwrap_or(0) as u32,
            boxes: v["boxes"].as_u64().unwrap_or(0) as u32,
            next_tier: v["next"].as_u64().map(|n| n as u32),
        }))
    })
    .flatten()
}

/// Steps of the show, 100 ms each. After READY_AT it waits for your tap.
const COIN_AT: u32 = 14;
const NEXT_AT: u32 = 40;
const READY_AT: u32 = 50;

/// The look: a glowing "system" panel. A beam of light drops, a shockwave
/// rings out with a short screen shake, sparks rise, and the panel's title
/// powers on letter by letter. Then the next tier's panel rises in.
const KEYFRAMES: &str = "
@keyframes sp-beam { 0% { transform: scaleY(0); opacity: 0; } 30% { transform: scaleY(1); opacity: 1; } 100% { transform: scaleY(1); opacity: 0.25; } }
@keyframes sp-ring { from { transform: translate(-50%,-50%) scale(0.2); opacity: 0.9; } to { transform: translate(-50%,-50%) scale(3.2); opacity: 0; } }
@keyframes sp-shake { 0%,100% { transform: translate(0,0); } 20% { transform: translate(-6px,3px); } 40% { transform: translate(5px,-4px); } 60% { transform: translate(-3px,2px); } 80% { transform: translate(2px,-1px); } }
@keyframes sp-rise { from { transform: translateY(0) scale(1); opacity: 0; } 15% { opacity: 1; } to { transform: translateY(-75vh) scale(0.4); opacity: 0; } }
@keyframes sp-panel { 0% { transform: scaleX(0.02) scaleY(0.02); opacity: 0; } 40% { transform: scaleX(1) scaleY(0.04); opacity: 1; } 100% { transform: scaleX(1) scaleY(1); opacity: 1; } }
@keyframes sp-glow { 0%,100% { box-shadow: 0 0 18px 2px rgba(56,189,248,0.55), inset 0 0 22px rgba(56,189,248,0.25); } 50% { box-shadow: 0 0 42px 8px rgba(56,189,248,0.85), inset 0 0 34px rgba(56,189,248,0.4); } }
@keyframes sp-letters { from { letter-spacing: 1.2em; opacity: 0; filter: blur(6px); } to { letter-spacing: 0.25em; opacity: 1; filter: blur(0); } }
@keyframes sp-up { from { transform: translateY(70px); opacity: 0; } to { transform: translateY(0); opacity: 1; } }
@keyframes sp-scan { from { background-position: 0 0; } to { background-position: 0 100px; } }
";

/// The panel's corner brackets.
const CORNERS: [&str; 4] = [
    "top-0 left-0 border-t-2 border-l-2",
    "top-0 right-0 border-t-2 border-r-2",
    "bottom-0 left-0 border-b-2 border-l-2",
    "bottom-0 right-0 border-b-2 border-r-2",
];

/// Mounted once in App, over every screen.
#[component]
pub fn ShelfParty() -> Element {
    let theme = use_theme();
    let mut party = use_signal(|| None::<Party>);
    let mut step = use_signal(|| 0u32);

    // look for queued celebrations, and run the show's clock
    use_hook(move || {
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<()>();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if tx.unbounded_send(()).is_err() {
                break;
            }
        });
        spawn(async move {
            use futures_util::StreamExt;
            let mut idle = 0u32;
            while rx.next().await.is_some() {
                if party.peek().is_some() {
                    // the show builds up, then holds until you tap
                    let now = *step.peek();
                    if now < READY_AT {
                        let s = now + 1;
                        step.set(s);
                        if s == COIN_AT {
                            // the reward is a fact: announce it, the coin card listens (events.rs)
                            let coins = party.peek().clone().map(|p| p.coins).unwrap_or(0);
                            if coins > 0 {
                                crate::events::emit(crate::events::AppEvent::CoinsEarned { amount: coins, why: "shelf" });
                            }
                        }
                    }
                } else {
                    // check the queue about once a second
                    idle += 1;
                    if idle >= 12 {
                        idle = 0;
                        if let Some(p) = next_party() {
                            crate::sfx::play(crate::sfx::Cue::Epic);
                            party.set(Some(p));
                            step.set(0);
                        }
                    }
                }
            }
        });
    });

    let Some(p) = party() else { return rsx! {} };
    let s = step();
    let title = theme.t("TIER COMPLETE").to_string();
    let tier_line = format!("{} · {} {}", p.theme, theme.t("Tier"), p.tier);
    let reward_line = if p.boxes > 0 {
        format!("+{} {} · +{} {}", p.coins, theme.t("coins"), p.boxes, theme.t("loot box"))
    } else {
        format!("+{} {}", p.coins, theme.t("coins"))
    };
    let next_line = p.next_tier.map(|n| format!("{} · {} {}", p.theme, theme.t("Tier"), n));
    let show_next = s >= NEXT_AT && next_line.is_some();
    // sparks rising from the bottom: column, size, delay, duration
    let sparks: Vec<(usize, String)> = (0..28)
        .map(|i| {
            let left = (i * 37 + 7) % 100;
            let size = 3 + (i % 4) * 2;
            let delay = (i % 9) as f32 * 0.22;
            let dur = 1.8 + (i % 5) as f32 * 0.4;
            let color = if i % 3 == 0 { "rgba(250,204,21,0.95)" } else { "rgba(125,211,252,0.95)" };
            (
                i,
                format!(
                    "position:absolute; bottom:-10px; left:{left}%; width:{size}px; height:{size}px; border-radius:9999px; background:{color}; box-shadow:0 0 10px 2px {color}; animation: sp-rise {dur}s ease-out {delay}s infinite;"
                ),
            )
        })
        .collect();
    let skip = move |_: MouseEvent| {
        // tap during the build-up: show it all at once; once it's all there: close
        let now = *step.peek();
        if now < READY_AT {
            if now < COIN_AT {
                let coins = party.peek().clone().map(|p| p.coins).unwrap_or(0);
                if coins > 0 {
                    crate::events::emit(crate::events::AppEvent::CoinsEarned { amount: coins, why: "shelf" });
                }
            }
            step.set(READY_AT);
        } else {
            party.set(None);
            step.set(0);
        }
    };
    let ready = s >= READY_AT;
    let panel = "relative w-full max-w-sm px-7 py-8 flex flex-col items-center gap-3 text-center bg-slate-950/90 border border-sky-400/70";
    let panel_style = "animation: sp-panel 0.6s cubic-bezier(.2,.9,.3,1.2) 0.25s both, sp-glow 2s ease-in-out 0.9s infinite; background-image: repeating-linear-gradient(0deg, rgba(56,189,248,0.06) 0 2px, transparent 2px 4px); animation-composition: replace;";

    rsx! {
        style { {KEYFRAMES} }
        div {
            class: "fixed inset-0 z-[75] flex flex-col items-center justify-center gap-8 px-6 overflow-hidden",
            style: "background: radial-gradient(ellipse at center, rgba(15,23,42,0.88) 0%, rgba(2,6,23,0.97) 70%); animation: sp-shake 0.45s ease-out 0.3s 1;",
            onclick: skip,

            // the beam of light, and the shockwave
            div {
                class: "absolute left-1/2 top-0 h-full w-40 -translate-x-1/2 pointer-events-none",
                style: "background: linear-gradient(180deg, rgba(125,211,252,0) 0%, rgba(125,211,252,0.35) 45%, rgba(250,204,21,0.25) 55%, rgba(125,211,252,0) 100%); transform-origin: top; animation: sp-beam 1.2s ease-out both; filter: blur(8px);",
            }
            for k in 0..3usize {
                div {
                    key: "ring{k}",
                    class: "absolute left-1/2 top-1/2 size-56 rounded-full border-2 border-sky-300 pointer-events-none",
                    style: format!("animation: sp-ring 1.4s ease-out {}s both;", 0.3 + k as f32 * 0.25),
                }
            }
            for (i , style) in sparks {
                span { key: "{i}", style }
            }

            // the system panel
            div { class: panel, style: panel_style,
                for (k , corner) in CORNERS.iter().enumerate() {
                    span {
                        key: "c{k}",
                        class: format!("absolute size-5 border-amber-300 {corner}"),
                    }
                }
                span { class: "text-[10px] font-semibold uppercase tracking-[0.4em] text-sky-300/80",
                    {theme.t("Vault")}
                }
                span {
                    class: "text-2xl font-black uppercase text-sky-100",
                    style: "animation: sp-letters 0.9s ease-out 0.7s both; text-shadow: 0 0 14px rgba(125,211,252,0.9);",
                    "{title}"
                }
                span { class: "h-px w-40 bg-gradient-to-r from-transparent via-sky-300 to-transparent" }
                span {
                    class: "text-lg font-bold text-white",
                    style: "animation: sp-up 0.6s ease-out 1.1s both;",
                    "{tier_line}"
                }
                span {
                    class: "flex items-center gap-2 text-base font-extrabold text-amber-300",
                    style: "animation: sp-up 0.6s ease-out 1.3s both; text-shadow: 0 0 12px rgba(250,204,21,0.8);",
                    Gift { class: "size-5" }
                    "{reward_line}"
                }
            }

            // the next tier powering on: a new stack of cards
            if show_next {
                div {
                    class: "relative flex flex-col items-center gap-3",
                    style: "animation: sp-up 0.7s ease-out both;",
                    span {
                        class: "text-xs font-black uppercase tracking-[0.35em] text-amber-300",
                        style: "animation: sp-letters 0.8s ease-out both; text-shadow: 0 0 12px rgba(250,204,21,0.8);",
                        {theme.t("New shelf unlocked")}
                    }
                    div { class: "relative h-24 w-44",
                        for (k , rot) in [(0usize, -12i32), (1, 0), (2, 12)] {
                            div {
                                key: "s{k}",
                                class: "absolute inset-0 border border-sky-400/70 bg-slate-900/90 flex items-center justify-center",
                                style: format!(
                                    "transform: rotate({rot}deg) translateX({}px); box-shadow: 0 0 16px rgba(56,189,248,0.5); transition: transform 0.6s ease-out;",
                                    rot * 3,
                                ),
                                Library { class: "size-8 text-sky-300" }
                            }
                        }
                    }
                    if let Some(n) = next_line {
                        span {
                            class: "text-xl font-extrabold text-white",
                            style: "text-shadow: 0 0 14px rgba(125,211,252,0.9);",
                            "{n}"
                        }
                    }
                }
            }
            if ready {
                p { class: "absolute bottom-10 text-xs font-bold uppercase tracking-[0.3em] text-sky-200 animate-pulse",
                    {theme.t("Tap to continue")}
                }
            }
        }
    }
}