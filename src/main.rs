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
mod stories;
mod speech;
mod speaking;
mod permissions; // the microphone permission (ask, or open the app's Settings page)
mod mic_access; // the card that asks for it
mod model_setup; // first launch: download the models that fit this phone
mod vault_news; // what a new story added to the Vault (toast, "Up next")
mod read_aloud; // reading a chapter aloud, and coins for reading
mod loot_reveal; // the loot box reveal: Italian, a flash of English, back to Italian
mod narrator; // natural voices Sara and Nicola (* licence to confirm before release)

mod story_model;

use app_data::use_app_data_provider;
use components::*;
use dioxus::prelude::*;
use models::use_model_provider;
use mic_access::MicWelcome; // the first-launch microphone card (src/mic_access.rs)
use model_setup::ModelSetup; // then the model download pop-up, and its progress strip
use loot_reveal::LootReveal; // plays over any screen when a box is opened
use vault_news::VaultToast; // "3 new words added to your Vault" when a story is ready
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
    use_app_state(); // 1. settings
    use_model_provider(); // 2. model thread (and the background story writer)
    downloads::use_download_provider(); // 3. model downloads

    // 4. the database, once: open it, then the launch check (drop books whose
    //    files were deleted, add folders that came back, add owned phrase packs)
    use_hook(|| {
        if let Err(e) = store::init() {
            eprintln!("{e}");
        }
        if let Some(root) = state::app_data_dir() {
            if let Some(report) = store::write(|tx| library::reconcile(tx, &root)) {
                if report.changed() {
                    eprintln!("library: {report:?}");
                }
            }
        }
    });

    use_app_data_provider(); // 5. learning data (reads the database opened above)

    rsx! {
        ScreenManager {}
        // first launch: ask for the microphone, once, over the app
        MicWelcome {}
        // then: download the models that fit this phone (runs in the background)
        ModelSetup {}
        // a story finished: say what it added to the Vault
        VaultToast {}
        // what a loot box just gave
        LootReveal {}
    }
}
