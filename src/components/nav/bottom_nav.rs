use dioxus::prelude::*;
use icons::{Dumbbell, Key, Store, TvMinimalPlay, Vault};

use super::settings::*; // SettingsDrawer (components/nav/settings.rs)
use crate::components::{use_theme, Tone};
use crate::screens::*; // KeyScreen, VaultScreen, MediaScreen, PracticeScreen, MarketScreen

const TAILWIND_CSS: Asset = asset!("/assets/tailwind.css");

/// The five tabs, left to right. Key sits in the middle and opens first.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum NavTab {
    Vault,
    Practice,
    #[default]
    Key,
    Media,
    Market,
}

impl NavTab {
    pub const ALL: [NavTab; 5] = [
        NavTab::Vault,
        NavTab::Practice,
        NavTab::Key,
        NavTab::Media,
        NavTab::Market,
    ];

    /// English label. Shown through `theme.t(...)`, which translates it.
    pub fn label(self) -> &'static str {
        match self {
            NavTab::Vault => "Vault",
            NavTab::Practice => "Practice",
            NavTab::Key => "Key",
            NavTab::Media => "Media",
            NavTab::Market => "Market",
        }
    }

    fn icon(self) -> Element {
        match self {
            NavTab::Vault => rsx! { Vault { class: "size-6" } },
            NavTab::Practice => rsx! { Dumbbell { class: "size-6" } },
            NavTab::Key => rsx! { Key { class: "size-7" } },
            NavTab::Media => rsx! { TvMinimalPlay { class: "size-6" } },
            NavTab::Market => rsx! { Store { class: "size-6" } },
        }
    }
}

#[component]
pub fn BottomNav(mut active: Signal<NavTab>) -> Element {
    let theme = use_theme();
    let gold = theme.tone(Tone::Gold);

    let bar = format!(
        "fixed bottom-0 inset-x-0 z-30 border-t pb-[env(safe-area-inset-bottom)] {} {}",
        theme.bg(),
        theme.line()
    );
    // the gold circle sits in a ring of the page colour, so it looks cut out of the bar
    let ring = if theme.dark { "ring-gray-900" } else { "ring-white" };
    let key_circle = format!(
        "-mt-7 flex size-[60px] items-center justify-center rounded-full shadow-lg ring-4 transition-transform active:scale-95 {} {ring}",
        gold.solid
    );

    // (tab, label, button class, label class, is current)
    let items: Vec<(NavTab, &'static str, String, String, bool)> = NavTab::ALL
        .iter()
        .map(|&tab| {
            let current = active() == tab;
            let colour = if current { gold.fg } else { theme.muted() };
            if tab == NavTab::Key {
                let label_colour = if current { gold.fg } else { theme.text() };
                (
                    tab,
                    theme.t(tab.label()),
                    "flex flex-col items-center justify-end gap-1 pb-1.5".to_string(),
                    format!("text-xs font-extrabold {label_colour}"),
                    current,
                )
            } else {
                (
                    tab,
                    theme.t(tab.label()),
                    format!("flex h-16 flex-col items-center justify-center gap-1 transition-colors {colour}"),
                    format!("text-[11px] {}", if current { "font-bold" } else { "font-medium" }),
                    current,
                )
            }
        })
        .collect();

    rsx! {
        nav { class: "{bar}",
            div { class: "mx-auto grid h-16 max-w-lg grid-cols-5 items-end",
                for (tab , label , button_class , label_class , current) in items {
                    button {
                        key: "{label}",
                        class: "{button_class}",
                        "aria-label": "{label}",
                        "aria-current": if current { "page" } else { "false" },
                        onclick: move |_| active.set(tab),
                        if tab == NavTab::Key {
                            span { class: "{key_circle}", {tab.icon()} }
                        } else {
                            {tab.icon()}
                        }
                        span { class: "{label_class}", "{label}" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ScreenManager() -> Element {
    // Settings are provided once, in App (use_app_state). Don't call it here too,
    // or the drawer and the rest of the app would each get their own copy.
    let theme = use_theme();
    let active = use_signal(NavTab::default); // opens on Key

    let page = format!("min-h-screen pb-24 {} {}", theme.bg(), theme.text());

    rsx! {
        document::Stylesheet { href: TAILWIND_CSS }

        div { class: "{page}",
            match active() {
                NavTab::Vault => rsx! {
                    VaultScreen {}
                },
                NavTab::Practice => rsx! {
                    PracticeScreen {}
                },
                NavTab::Key => rsx! {
                    KeyScreen {}
                },
                NavTab::Media => rsx! {
                    MediaScreen {}
                },
                NavTab::Market => rsx! {
                    MarketScreen {}
                },
            }
        }

        BottomNav { active }
        SettingsDrawer {} // last, so it slides over everything
    }
}
