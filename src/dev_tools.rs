//! TEMPORARY: test buttons for the celebrations, at the bottom of Settings.
//! REMOVE BEFORE RELEASE (listed in REVISIT.md → "Remove before release"):
//!   1. delete this file;
//!   2. delete `mod dev_tools;` in main.rs;
//!   3. delete `crate::dev_tools::CelebrationTest {}` in components/nav/settings.rs.
//!
//! The buttons only play the shows. No coins, boxes or progress change.

use dioxus::prelude::*;
use icons::Sparkles;
use rusqlite::params;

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

#[component]
pub fn CelebrationTest() -> Element {
    let theme = use_theme();
    rsx! {
        div { class: format!("rounded-2xl p-3 flex flex-col gap-2 border border-dashed {}", theme.line()),
            div { class: "flex items-center gap-2",
                Sparkles { class: "size-4 text-amber-400" }
                span { class: "font-bold text-sm flex-1", {theme.t("Test the celebrations")} }
            }
            p { class: format!("text-xs {}", theme.muted()), {theme.t("For testing only: these play the shows without giving anything.")} }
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
                    onclick: move |_| crate::coin_burst::show(30, "Lucky! ×3 coins"),
                }
                Button {
                    label: theme.t("Round complete"),
                    variant: ButtonVariant::Outline,
                    size: Size::Sm,
                    onclick: move |_| crate::coin_burst::show(10, "Round complete"),
                }
            }
        }
    }
}
