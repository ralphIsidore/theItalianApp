mod audio;
mod components;
mod models;
mod state;

use components::*;
use dioxus::prelude::*;
use models::use_model_provider;
use state::use_app_state;

const FAVICON: Asset = asset!("/assets/favicon.ico");
const MAIN_CSS: Asset = asset!("/assets/main.css");
const HEADER_SVG: Asset = asset!("/assets/header.svg");
const TAILWIND_CSS: Asset = asset!("/assets/tailwind.css");

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
     use_app_state(); // every ui piece reads theme + language from this
    let mut text = use_signal(String::new); // only for SearchField


    let days: Vec<DayMark> = (0..84)
    .map(|i| match i {
        83 => DayMark::Today,             // the last day is today
        60 | 75 => DayMark::Drop,         // practised + surprise drop
        _ if i % 4 == 3 => DayMark::None, // some days off
        _ => DayMark::Practised,
    })
    .collect();


    rsx! {
        document::Stylesheet { href: TAILWIND_CSS }
        div { class: "min-h-screen p-6 bg-gray-900 text-white",
            // ↓ put ONE piece here
            Calendar {
                days,
                today_weekday: 3,
                note: "Every dot is a day you showed up.",
            }
        }
    }
}