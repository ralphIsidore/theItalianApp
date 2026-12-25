use dioxus::prelude::*;
use icons::{BookOpen, Film, Music};

use crate::components::*; // TopTabs, Tab

#[component]
pub fn MediaScreen() -> Element {
    let active = use_signal(|| 0);
    let tabs = vec![
        Tab::new("Books", "Libri",  || rsx! { BookOpen { class: "size-5" } }),
        Tab::new("Music", "Musica", || rsx! { Music { class: "size-5" } }),
        Tab::new("Video", "Video",  || rsx! { Film { class: "size-5" } }),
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
                    Musicpage {}

                },
                _ => rsx! {
                    VideoPage {}
                },
            }
        }
    }
}