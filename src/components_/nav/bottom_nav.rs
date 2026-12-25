use dioxus::prelude::*;
use icons::{Dumbbell, Key, TvMinimalPlay, Vault};

use crate::components::screens::*; // KeyScreen, VaultScreen, MediaScreen, PracticeScreen
use crate::state::*;               // use_app_state, use_settings, Language
use super::settings::*;            // SettingsDrawer

const TAILWIND_CSS: Asset = asset!("/assets/tailwind.css");

/// A bottom-nav tab: English label, Italian label.
const TABS: [(&str, &str); 4] = [
    ("Key", "Chiave"),
    ("Vault", "Cassaforte"),
    ("Media", "Media"),
    ("Practice", "Pratica"),
];

#[component]
pub fn BottomNav(active: Signal<usize>) -> Element {
    let s = use_settings()();

    let nav_class = if s.dark_mode {
        "fixed bottom-0 inset-x-0 z-30 border-t border-gray-700 bg-gray-800"
    } else {
        "fixed bottom-0 inset-x-0 z-30 border-t border-gray-200 bg-white"
    };
    let idle = if s.dark_mode { "text-gray-400" } else { "text-gray-500" };

    rsx! {
        nav { class: nav_class,
            div { class: "grid grid-cols-4 h-16 max-w-lg mx-auto",
                for (i , (en , it)) in TABS.iter().enumerate() {
                    button {
                        class: if active() == i { "flex flex-col items-center justify-center gap-1 text-green-600".to_string() } else { format!("flex flex-col items-center justify-center gap-1 {idle}") },
                        onclick: move |_| active.set(i),
                        match i {
                            0 => rsx! {
                                Key { class: "size-5" }
                            },
                            1 => rsx! {
                                Vault { class: "size-5" }
                            },
                            2 => rsx! {
                                TvMinimalPlay { class: "size-5" }
                            },
                            _ => rsx! {
                                Dumbbell { class: "size-5" }
                            },
                        }
                        span { class: "text-xs",
                            match s.language {
                                Language::English => *en,
                                Language::Italian => *it,
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ScreenManager() -> Element {
    let settings = use_app_state();
    let active = use_signal(|| 0);

    rsx! {
        document::Stylesheet { href: TAILWIND_CSS }

        div { class: if settings().dark_mode { "min-h-screen pb-20 bg-gray-900 text-white" } else { "min-h-screen pb-20 bg-white text-black" },
            match active() {
                0 => rsx! {
                    KeyScreen {}
                },
                1 => rsx! {
                    VaultScreen {}
                },
                2 => rsx! {
                    MediaScreen {}
                },
                _ => rsx! {
                    PracticeScreen {}
                },
            }
        }

        BottomNav { active }
        SettingsDrawer {} // last, so it slides over everything
    }
}