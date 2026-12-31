// src/dev_tools.rs
//! TEMPORARY: test buttons for the celebrations and for free coins, at the
//! bottom of Settings.
//! REMOVE BEFORE RELEASE (listed in REVISIT.md → "Remove before release"):
//!   1. delete this file;
//!   2. delete `mod dev_tools;` in main.rs;
//!   3. delete `crate::dev_tools::CelebrationTest {}` in components/nav/settings.rs;
//!   4. delete `test_give_coins` and `test_reset_coins` in shop.rs.
//!
//! The celebration buttons publish the coins on the bus (events.rs) so the
//! coin card shows them, exactly like a real payout would.
//! The coin buttons give real coins through the wallet and the ledger, so
//! the coin card, the Market, bets and watch time can be tried out.

use dioxus::prelude::*;
use icons::{Coins, Sparkles};
use rusqlite::params;

use crate::app_data::use_app_data;
use crate::components::*;
use crate::store;

/// Put a made-up "tier complete" on the celebration queue (shelf_party.rs
/// picks it up within about a second). Display only: nothing is paid.
fn queue_test_tier() {
    store::write(|tx| {
        let raw: Option<String> = tx.query_row("SELECT value FROM meta WHERE key = 'shelf_parties'", [], |r| r.get(0)).ok();
        let mut list: Vec<serde_json::Value> = raw.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        list.push(serde_json::json!({ "theme": "Cibo", "tier": 1, "coins": 50, "boxes": 1, "next": 2 }));
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('shelf_parties', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![serde_json::to_string(&list).unwrap_or_else(|_| "[]".into())],
        )
    });
}

/// How many coins a tap gives.
const COIN_STEPS: [u32; 5] = [10, 50, 100, 500, 1000];

#[component]
pub fn CelebrationTest() -> Element {
    let theme = use_theme();
    let app = use_app_data();
    let mut tick = use_signal(|| 0u32);
    let _ = tick();
    let balance = store::read(|c| Ok(crate::shop::coins(c))).unwrap_or(0);

    rsx! {
        div { class: format!("rounded-2xl p-3 flex flex-col gap-2 border border-dashed {}", theme.line()),
            div { class: "flex items-center gap-2",
                Sparkles { class: "size-4 text-amber-400" }
                span { class: "font-bold text-sm flex-1", {theme.t("Test the celebrations")} }
            }
            p { class: format!("text-xs {}", theme.muted()),
                {theme.t("For testing only: these play the shows without giving anything.")}
            }
            div { class: "flex flex-wrap gap-2",
                Button {
                    label: theme.t("Tier complete"),
                    tone: Tone::Blue,
                    size: Size::Sm,
                    onclick: move |_| queue_test_tier(),
                }
                Button {
                    label: theme.t("Lucky! ×3 coins"),
                    tone: Tone::Gold,
                    size: Size::Sm,
                    onclick: move |_| {
                        // on the bus: the coin card listens (events.rs)
                        crate::events::emit(crate::events::AppEvent::CoinsEarned {
                            amount: 30,
                            why: "lucky",
                        });
                    },
                }
                Button {
                    label: theme.t("Round complete"),
                    variant: ButtonVariant::Outline,
                    size: Size::Sm,
                    onclick: move |_| {
                        // on the bus: the coin card listens (events.rs)
                        crate::events::emit(crate::events::AppEvent::CoinsEarned {
                            amount: 10,
                            why: "round",
                        });
                    },
                }
            }

            // free coins for trying the shop, bets, watch time and the coin card
            div { class: "flex items-center gap-2 pt-2 border-t border-dashed border-current/20",
                Coins { class: "size-4 text-amber-400" }
                span { class: "font-bold text-sm flex-1", "Test coins" }
                span { class: "text-sm font-semibold tabular-nums", "{balance}" }
            }
            div { class: "flex flex-wrap gap-2",
                for amount in COIN_STEPS {
                    Button {
                        key: "{amount}",
                        label: format!("+{amount}"),
                        variant: ButtonVariant::Outline,
                        tone: Tone::Gold,
                        size: Size::Sm,
                        onclick: move |_| {
                            crate::shop::test_give_coins(amount);
                            app.refresh_after_practice();
                            tick += 1;
                        },
                    }
                }
                Button {
                    label: "Reset to 0",
                    variant: ButtonVariant::Ghost,
                    tone: Tone::Coral,
                    size: Size::Sm,
                    onclick: move |_| {
                        crate::shop::test_reset_coins();
                        app.refresh_after_practice();
                        tick += 1;
                    },
                }
            }
        }
    }
}