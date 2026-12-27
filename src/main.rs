mod app_data;
mod audio;
mod components;
mod db;
mod i18n;
mod models;
mod pages;
mod progress;
mod screens;
mod shared_data;
mod state;
mod store;

mod library;
mod pictures;

mod downloads;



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

    downloads::use_download_provider();


    
use_hook(|| {
    if let Err(e) = store::init() {
        eprintln!("{e}");
    }
    // check the book folders: drop books that were deleted, add folders that came back
    if let Some(root) = state::app_data_dir() {
        store::write(|tx| library::reconcile(tx, &root));
    }
});

    use_hook(|| {
    if let Err(e) = store::init() {
        eprintln!("{e}");
    }
    // launch check: drop books whose files were deleted, add folders that have a book.json
    if let Some(root) = state::app_data_dir() {
        if let Some(report) = store::write(|tx| library::reconcile(tx, &root)) {
            if report.changed() {
                eprintln!("library: {report:?}");
            }
        }
    }
});
use_app_data_provider();


    use_app_data_provider();  // 4. learning data
    rsx! {
        ScreenManager {}
    }
}