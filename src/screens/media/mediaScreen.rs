use dioxus::prelude::*;
use icons::{BookOpen, Film, Music};

use crate::components::*; // TopTabs, Tab
use crate::pages::*;      // BookPage, Musicpage, VideoPage
use crate::state::provide_media_library;

#[component]
pub fn MediaScreen() -> Element {
    provide_media_library(); // gives Books / Music / Video their library

    let active = use_signal(|| 0);
    let tabs = vec![
        Tab::new("Books", || rsx! { BookOpen { class: "size-5" } }),
        Tab::new("Music", || rsx! { Music { class: "size-5" } }),
        Tab::new("Video", || rsx! { Film { class: "size-5" } }),
    ];

    rsx! {
        h1 { class: "p-4", "Media" }
        TopTabs { tabs, active }
        div { class: "p-4",
            match active() {
                0 => rsx! {
                    BookPage {}
                },
                1 => rsx! {
                    // your songs, lyrics player and "Add music" (pages/media/music.rs)
                    Musicpage {}
                },
                _ => rsx! {
                    VideoPage {}
                },
            }
        }
    }
}