//! Every icon the ui components draw themselves, in one place.
//! If your `icons` crate names one differently, fix it here only.
//! (Icons you pass into a component as a prop come from your own screens.)


use dioxus::prelude::*;

use super::*;


pub use icons::{
    BookOpen, Check, ChevronLeft, Clock, Coins, Film, Gift, Heart, Lock, Mic, Music, Pause, Play,
    Plus, Search, Star, Upload, Volume2, X, Zap,
};


/// Two people chatting: the Speak tab's icon.
/// Same 24×24 stroke style as the icons crate, so it follows the theme.
#[component]
pub fn SpeakIcon(#[props(default)] class: String) -> Element {
    rsx! {
        svg {
            class: "{class}",
            xmlns: "http://www.w3.org/2000/svg",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "2",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            // speech bubble above them
            rect {
                x: "7",
                y: "2",
                width: "10",
                height: "6",
                rx: "2",
            }
            // its tail, pointing down between the two heads
            path { d: "M10.5 8l1.5 2 1.5-2" }
            // two dots in the bubble
            circle {
                cx: "10",
                cy: "5",
                r: "0.8",
                fill: "currentColor",
                stroke: "none",
            }
            circle {
                cx: "14",
                cy: "5",
                r: "0.8",
                fill: "currentColor",
                stroke: "none",
            }
            // left person: head and shoulders
            circle { cx: "6.5", cy: "13", r: "2.5" }
            path { d: "M2 21c0-2.2 2-4 4.5-4s4.5 1.8 4.5 4" }
            // right person: head and shoulders
            circle { cx: "17.5", cy: "13", r: "2.5" }
            path { d: "M13 21c0-2.2 2-4 4.5-4s4.5 1.8 4.5 4" }
        }
    }
}