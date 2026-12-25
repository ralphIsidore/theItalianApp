mod app_data;
mod audio;
mod components;
mod db;
mod i18n;
mod models;
mod pages;
mod screens;
mod shared_data;
mod state;
mod store;

use app_data::use_app_data_provider;
use components::*;
use dioxus::prelude::*;
use models::use_model_provider;
use state::{use_app_state}; // ← your real name

const FAVICON: Asset = asset!("/assets/favicon.ico");
const MAIN_CSS: Asset = asset!("/assets/main.css");
const HEADER_SVG: Asset = asset!("/assets/header.svg");
const TAILWIND_CSS: Asset = asset!("/assets/tailwind.css");

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    use_app_state();          // 1. settings
    use_model_provider();     // 2. model thread
    use_hook(|| {             // 3. database
        if let Err(e) = store::init() {
            eprintln!("{e}");
        }
    });
    use_app_data_provider();  // 4. learning data
    rsx! {
        ScreenManager {}
    }
}