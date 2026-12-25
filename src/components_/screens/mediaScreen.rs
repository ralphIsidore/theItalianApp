use dioxus::prelude::*;
use icons::{BookOpen, Film, Music, Plus};

use crate::components::*; // BookPage, Musicpage, VideoPage, Tab
use crate::state::*; // Language, MediaKind, use_media_library, use_settings

const MEDIA_CSS: Asset = asset!("/assets/media.css");

#[component]
pub fn MediaScreen() -> Element {
    let mut active = use_signal(|| 1); // open on Music, like the mockup
    let mut picks = use_signal(|| 0); // remounts the file input after each pick
    let mut library = provide_media_library();
    let tabs = vec![
        Tab::new("Books", "Libri", || rsx! { BookOpen { class: "size-5" } }),
        Tab::new("Music", "Musica", || rsx! { Music { class: "size-5" } }),
        Tab::new("Video", "Video", || rsx! { Film { class: "size-5" } }),
    ];

    let s = use_settings()();
    let kind = match active() {
        0 => MediaKind::Book,
        1 => MediaKind::Song,
        _ => MediaKind::Video,
    };
    let add_label = match (kind, s.language) {
        (MediaKind::Book, Language::English) => "Add book",
        (MediaKind::Song, Language::English) => "Add song",
        (MediaKind::Video, Language::English) => "Add video",
        (MediaKind::Book, Language::Italian) => "Aggiungi libro",
        (MediaKind::Song, Language::Italian) => "Aggiungi canzone",
        (MediaKind::Video, Language::Italian) => "Aggiungi video",
    };

    rsx! {
        document::Stylesheet { href: MEDIA_CSS }

        div {
            class: if s.dark_mode { "media min-h-screen" } else { "media light min-h-screen" },

            // Header: title + add button (opens the file picker)
            div { class: "media-head",
                h1 { class: "media-title", "Media" }
                // Hidden file input inside the label: clicking "Add …" opens the
                // OS file picker for this tab's media kind.
                label { class: "media-add",
                    input {
                        key: picks(),
                        r#type: "file",
                        class: "media-file-pick",
                        accept: kind.accept(),
                        onchange: move |e: FormEvent| {
                            for file in e.files() {
                                library.write().add(kind, &file.name(), file.size());
                            }
                            // Remount the input so the same file can be re-picked.
                            picks.set(picks() + 1);
                        },
                    }
                    Plus { class: "size-5" }
                    "{add_label}"
                }
            }

            // Segmented tabs (Books / Music / Video)
            div { class: "media-tabs",
                for (i, tab) in tabs.iter().enumerate() {
                    button {
                        class: if i == active() { "media-tab on" } else { "media-tab" },
                        onclick: move |_| { active.set(i) },
                        span {
                            {(tab.icon)()}
                            "{tab.label(s.language)}"
                        }
                    }
                }
            }

            // Active tab content
            match active() {
                0 => rsx! { BookPage {} },
                1 => rsx! { Musicpage {} },
                _ => rsx! { VideoPage {} },
            }
        }
    }
}
