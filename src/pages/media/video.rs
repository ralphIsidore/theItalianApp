use dioxus::prelude::*;
use icons::Film;

use crate::pages::media::fmt_size;
// use crate::components::fmt_size; // media::fmt_size
use crate::state::*; // Language, MediaKind, use_media_library
use super::TILE_COLORS;

#[component]
pub fn VideoPage() -> Element {
    let library = use_media_library();
    let s = use_settings()();
    let videos = library().items(MediaKind::Video).to_vec();

    let (all_videos, empty) = match s.language {
        Language::English => ("All videos", "No videos yet — tap Add video"),
        Language::Italian => ("Tutti i video", "Nessun video ancora — tocca Aggiungi video"),
    };

    rsx! {
        // Subtabs: All videos / Playlists (playlists coming later)
        div { class: "media-subtabs",
            button { class: "on", "{all_videos} {videos.len()}" }
            button { "Playlists 0" }
        }

        // Video list
        if videos.is_empty() {
            p { class: "media-empty", "{empty}" }
        } else {
            div { class: "media-list",
                for (i , video) in videos.iter().enumerate() {
                    div { class: "media-row",
                        div {
                            class: "media-row-tile",
                            style: "background: {TILE_COLORS[i % TILE_COLORS.len()]}",
                            Film { class: "size-5" }
                        }
                        div { class: "media-row-main",
                            p { class: "media-row-title", "{video.name}" }
                            p { class: "media-row-meta", "Video · {fmt_size(video.size)}" }
                        }
                    }
                }
            }
        }
    }
}
