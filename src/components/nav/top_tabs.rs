use dioxus::prelude::*;

use crate::components::{use_theme, Tone};

/// One tab: its English label (translated on screen) and a function that draws its icon.
#[derive(Clone)]
pub struct Tab {
    pub label: &'static str,
    pub icon: fn() -> Element,
}

// Compare by label only (comparing function pointers isn't reliable).
impl PartialEq for Tab {
    fn eq(&self, other: &Self) -> bool {
        self.label == other.label
    }
}

impl Tab {
    pub const fn new(label: &'static str, icon: fn() -> Element) -> Self {
        Self { label, icon }
    }
}

/// Tabs along the top of a screen. Same look as the bottom nav.
#[component]
pub fn TopTabs(tabs: Vec<Tab>, mut active: Signal<usize>) -> Element {
    let theme = use_theme();
    let gold = theme.tone(Tone::Gold);

    let bar = format!("sticky top-0 z-30 border-b {} {}", theme.bg(), theme.line());
    let items: Vec<(usize, &'static str, fn() -> Element, String)> = tabs
        .iter()
        .enumerate()
        .map(|(i, tab)| {
            let look = if active() == i {
                format!("border-b-2 font-bold {} {}", gold.border, gold.fg)
            } else {
                format!("border-b-2 border-transparent {}", theme.muted())
            };
            (
                i,
                theme.t(tab.label),
                tab.icon,
                format!("flex-1 flex flex-col items-center justify-center gap-1 {look}"),
            )
        })
        .collect();

    rsx! {
        nav { class: "{bar}",
            div { class: "flex h-16 max-w-lg mx-auto",
                for (i , label , icon , class) in items {
                    button {
                        key: "{i}",
                        class: "{class}",
                        onclick: move |_| active.set(i),
                        {icon()}
                        span { class: "text-xs", "{label}" }
                    }
                }
            }
        }
    }
}
