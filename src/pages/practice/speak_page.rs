// src/pages/practice/speak_page.rs
//! Speak: talk with a character, by voice, using words you know.
//! (First build: the screen. The chat loop comes next.)

use dioxus::prelude::*;
use icons::Mic;

use crate::components::*;

#[component]
pub fn SpeakPage() -> Element {
    let theme = use_theme();
    rsx! {
        Card {
            icon: rsx! {
                Mic { class: "size-5" }
            },
            title: theme.t("Speak is coming soon"),
            subtitle: theme.t("Have a short voice conversation using the words you know."),
        }
    }
}