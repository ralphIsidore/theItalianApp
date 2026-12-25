use dioxus::prelude::*;
use icons::{Music, Pause, Play};

use crate::pages::media::fmt_size;

// use crate::components::fmt_size; // media::fmt_size
use crate::state::*; // Language, MediaKind, use_media_library, use_settings
use super::TILE_COLORS;

/// One song in the mock list.
#[derive(Clone, Copy)]
struct Song {
    title: &'static str,
    artist: &'static str,
    /// percent of the lyrics the learner knows
    known: u8,
    /// tile colour in the list (and in the now playing card)
    color: &'static str,
    /// `[dim line, main line, dim line]` shown in the lyrics block
    lyrics: [&'static str; 3],
    /// words highlighted in green on the main line
    highlights: &'static [&'static str],
}

const SONGS: &[Song] = &[
    Song {
        title: "Canzone del mare",
        artist: "[Artist]",
        known: 78,
        color: "#f0836a",
        lyrics: [
            "Sotto il cielo di settembre",
            "Cammino piano verso il mare, aspetto te",
            "e la luna resta qui",
        ],
        highlights: &["piano", "mare"],
    },
    Song {
        title: "Notte d'estate",
        artist: "[Artist]",
        known: 61,
        color: "#6f5fae",
        lyrics: [
            "La città dorme piano",
            "e io resto a guardare il cielo",
            "ad aspettare il sole",
        ],
        highlights: &["guardare"],
    },
    Song {
        title: "Sotto il cielo",
        artist: "[Artist]",
        known: 85,
        color: "#417f99",
        lyrics: [
            "Sotto il cielo di luglio",
            "balliamo senza fine, tu e io",
            "con il vento nei capelli",
        ],
        highlights: &["balliamo"],
    },
    Song {
        title: "La strada di casa",
        artist: "[Artist]",
        known: 49,
        color: "#71904f",
        lyrics: [
            "Torno lungo la strada di casa",
            "con il cuore pieno di te",
            "e il mare che mi chiama",
        ],
        highlights: &["strada"],
    },
];

/// One word of the main lyric line, highlighted if it is in `highlights`.
/// Adjacent words get an explicit leading space — Dioxus renders sibling
/// elements flush, so the space has to travel with the word.
fn word(w: &str, first: bool, highlights: &[&str]) -> Element {
    let bare: String = w.chars().filter(|c| c.is_alphanumeric()).collect();
    let text = if first {
        w.to_string()
    } else {
        format!(" {w}")
    };
    if highlights.iter().any(|h| h.eq_ignore_ascii_case(&bare)) {
        rsx! {
            span { class: "hl", "{text}" }
        }
    } else {
        rsx! { "{text}" }
    }
}

#[component]
pub fn Musicpage() -> Element {
    let mut now_playing = use_signal(|| 0);
    let mut is_playing = use_signal(|| true); // the mockup shows the song playing
    let mut sub = use_signal(|| 0); // 0 = all songs, 1 = playlists
    let progress = use_signal(|| 35u8); // percent, static for now

    let s = use_settings()();
    let library = use_media_library();
    let song = SONGS[now_playing()];
    let added = library().items(MediaKind::Song).to_vec();

    let (known_word, all_songs, playlists, now_playing_label, sing_it, empty, added_word) =
        match s.language {
            Language::English => (
                "known",
                "All songs",
                "Playlists",
                "Now playing",
                "Sing it",
                "No playlists yet",
                "Added",
            ),
            Language::Italian => (
                "conosciuto",
                "Tutte le canzoni",
                "Playlist",
                "In riproduzione",
                "Cantala",
                "Nessuna playlist ancora",
                "Aggiunta",
            ),
        };

    let progress_style = format!("width: {progress}%");

    rsx! {
        // now playing card
        div { class: "media-card",
            div { class: "media-card-top",
                div { class: "media-tile",
                    Music { class: "size-5" }
                }
                div {
                    p { class: "media-eyebrow", "{now_playing_label}" }
                    p { class: "media-song", "{song.title}" }
                    p { class: "media-meta", "{song.artist} · {song.known}% {known_word}" }
                }
            }

            div { class: "media-lyrics",
                p { class: "dim", "{song.lyrics[0]}" }
                p { class: "main",
                    {
                        song.lyrics[1]
                            .split(' ')
                            .enumerate()
                            .map(|(wi, w)| word(w, wi == 0, song.highlights))
                    }
                }
                p { class: "dim", "{song.lyrics[2]}" }
            }

            div { class: "media-player",
                button {
                    class: "media-pause",
                    onclick: move |_| is_playing.set(!is_playing()),
                    if is_playing() {
                        Pause { class: "size-5" }
                    } else {
                        Play { class: "size-5" }
                    }
                }
                div { class: "media-progress",
                    i { style: "{progress_style}" }
                }
                button {
                    class: "media-sing",
                    // TODO: hand the song over to the Sing practice page
                    onclick: move |_| {},
                    "{sing_it}"
                }
            }
        }

        // all songs / playlists sub-tabs
        div { class: "media-subtabs",
            button { class: if sub() == 0 { "on" } else { "" }, onclick: move |_| sub.set(0),
                "{all_songs} {SONGS.len() + added.len()}"
            }
            button { class: if sub() == 1 { "on" } else { "" }, onclick: move |_| sub.set(1), "{playlists} 0" }
        }

        if sub() == 0 {
            div { class: "media-list",
                for (i , song) in SONGS.iter().enumerate() {
                    button {
                        class: "media-row",
                        onclick: move |_| {
                            now_playing.set(i);
                            is_playing.set(true);
                        },
                        div {
                            class: "media-row-tile",
                            style: "background: {song.color}",
                            Music { class: "size-5" }
                        }
                        div { class: "media-row-main",
                            p { class: "media-row-title", "{song.title}" }
                            p { class: "media-row-meta",
                                "{song.artist} · {song.known}% {known_word}"
                            }
                        }
                        div { class: "media-row-play",
                            Play { class: "size-5" }
                        }
                    }
                }
                // songs the user added from the file system
                for (i , song) in added.iter().enumerate() {
                    div { class: "media-row",
                        div {
                            class: "media-row-tile",
                            style: "background: {TILE_COLORS[i % TILE_COLORS.len()]}",
                            Music { class: "size-5" }
                        }
                        div { class: "media-row-main",
                            p { class: "media-row-title", "{song.name}" }
                            p { class: "media-row-meta", "{added_word} · {fmt_size(song.size)}" }
                        }
                        div { class: "media-row-play",
                            Play { class: "size-5" }
                        }
                    }
                }
            }
        } else {
            p { class: "media-empty", "{empty}" }
        }
    }
}
