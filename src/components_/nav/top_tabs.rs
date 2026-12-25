use dioxus::prelude::*;

use crate::state::*; // Language, use_settings

/// One tab: its label in each language, and a function that draws its icon.
#[derive(Clone)]
pub struct Tab {
    pub en: &'static str,
    pub it: &'static str,
    pub icon: fn() -> Element,
}

// Compare by label only (comparing function pointers isn't reliable).
impl PartialEq for Tab {
    fn eq(&self, other: &Self) -> bool {
        self.en == other.en && self.it == other.it
    }
}

impl Tab {
    pub const fn new(en: &'static str, it: &'static str, icon: fn() -> Element) -> Self {
        Self { en, it, icon }
    }

    pub fn label(&self, lang: Language) -> &'static str {
        match lang {
            Language::English => self.en,
            Language::Italian => self.it,
        }
    }
}

/// Tabs along the top of a screen. Same look as the bottom nav.
#[component]
pub fn TopTabs(tabs: Vec<Tab>, active: Signal<usize>) -> Element {
    let s = use_settings()();

    let bar = if s.dark_mode {
        "sticky top-0 z-30 border-b border-gray-700 bg-gray-800"
    } else {
        "sticky top-0 z-30 border-b border-gray-200 bg-white"
    };
    let idle = if s.dark_mode { "text-gray-400" } else { "text-gray-500" };

    rsx! {
        nav { class: bar,
            div { class: "flex h-16 max-w-lg mx-auto",
                for (i , tab) in tabs.iter().enumerate() {
                    button {
                        class: if active() == i { "flex-1 flex flex-col items-center justify-center gap-1 border-b-2 border-green-600 text-green-600"
                            .to_string() } else { format!(
                            "flex-1 flex flex-col items-center justify-center gap-1 border-b-2 border-transparent {idle}",
                        ) },
                        onclick: move |_| active.set(i),
                        {(tab.icon)()}
                        span { class: "text-xs", "{tab.label(s.language)}" }
                    }
                }
            }
        }
    }
}