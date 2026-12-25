pub mod data; // reads only this screen uses

use dioxus::prelude::*;
use icons::{MicVocal, Puzzle, Speech};

use crate::components::*;

#[component]
pub fn PracticeScreen() -> Element {
    let active = use_signal(|| 0);
    let tabs = vec![
        Tab::new("Speak", "Parla",  || rsx! { Speech { class: "size-5" } }),
        Tab::new("Match", "Abbina", || rsx! { Puzzle { class: "size-5" } }),
        Tab::new("Sing",  "Canta",  || rsx! { MicVocal { class: "size-5" } }),
    ];

    rsx! {
        h1 { class: "p-4", "Practice" }
        TopTabs { tabs, active }
        div { class: "p-4",
            match active() {
                0 => rsx! {
                    PracticeSpeak {}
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