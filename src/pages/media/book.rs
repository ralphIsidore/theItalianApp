use dioxus::prelude::*;
use icons::BookOpen;


use crate::pages::media::fmt_size;

// use crate::components::fmt_size; // media::fmt_size
use crate::state::*; // Language, MediaKind, use_media_library
use super::TILE_COLORS;

#[component]
pub fn BookPage() -> Element {
    let library = use_media_library();
    let s = use_settings()();
    let books = library().items(MediaKind::Book).to_vec();

    let (all_books, empty) = match s.language {
        Language::English => ("All books", "No books yet — tap Add book"),
        Language::Italian => ("Tutti i libri", "Nessun libro ancora — tocca Aggiungi libro"),
    };

    rsx! {
        // Subtabs: All books / Playlists (playlists coming later)
        div { class: "media-subtabs",
            button { class: "on", "{all_books} {books.len()}" }
            button { "Playlists 0" }
        }

        // Book list
        if books.is_empty() {
            p { class: "media-empty", "{empty}" }
        } else {
            div { class: "media-list",
                for (i , book) in books.iter().enumerate() {
                    div { class: "media-row",
                        div {
                            class: "media-row-tile",
                            style: "background: {TILE_COLORS[i % TILE_COLORS.len()]}",
                            BookOpen { class: "size-5" }
                        }
                        div { class: "media-row-main",
                            p { class: "media-row-title", "{book.name}" }
                            p { class: "media-row-meta", "Book · {fmt_size(book.size)}" }
                        }
                    }
                }
            }
        }
    }
}
