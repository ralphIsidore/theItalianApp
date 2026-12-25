use dioxus::prelude::*;
use icons::{MicVocal, Puzzle, Speech};

use crate::components::*; // TopTabs, Tab
use crate::pages::*;      // PracticeSpeak

#[component]
pub fn PracticeScreen() -> Element {
    let active = use_signal(|| 0);
    let tabs = vec![
       Tab::new("Speak", || rsx! { Speech { class: "size-5" } }),
Tab::new("Match", || rsx! { Puzzle { class: "size-5" } }),
Tab::new("Sing",  || rsx! { MicVocal { class: "size-5" } }),
    ];

    rsx! {
        h1 { class: "p-4", "Practice" }
        TopTabs { tabs, active }
        div { class: "p-4",
            match active() {
                0 => rsx! {
                    p { "blankx" }
                    // PracticeScreen {}
                },
                1 => rsx! {
                    p { "Match" }
                },
                _ => rsx! {
                    p { "Sing" }
                },
            }
        }
    }
}