//! Music → Made for you: songs written from the words you're learning.
//!
//! The skeleton for AI songs (the one place real money will be used, see
//! EXCEPTIONS.md):
//! 1. Write: your phone's story writer turns 8–12 of your familiar words into
//!    short Italian lyrics (two verses and a chorus). Free, on the phone.
//!    Saved as a generated song with no sound yet: you can read it with its
//!    emoji hints, and its words are linked like any song's.
//! 2. Sing (not switched on yet): the lyrics go to MiniMax Music on fal
//!    (about $0.15 a song) with your fal key, over HTTPS; the MP3 that comes
//!    back is saved and plays in the normal player. `sing()` is where that
//!    call goes; today it only says it's not switched on.
//!
//! The fal key: pasted in this tab, kept in a private file in the app's own
//! folder (never in the database, so backups don't carry it), shown only as
//! "fal-…1234". For a paid release the key must NOT be in the app at all:
//! the app calls your own small server, which holds the key. See REVISIT.md.

use std::path::PathBuf;

use dioxus::prelude::*;
use icons::{Download, Key, Music, Sparkles, Trash2, WandSparkles, X};
use rusqlite::{params, Connection, Result};

use crate::components::*;
use crate::models::use_model_manager;
use crate::state::{app_data_dir, use_settings, ModelKind};
use crate::store;

// ---------- the songs ----------

/// A song written for you.
#[derive(Clone, PartialEq, Debug)]
pub struct MadeSong {
    pub id: String,
    pub title: String,
    pub words: Vec<String>,
    /// sung yet (has its sound)?
    pub sung: bool,
}

/// One song made for you, by id.
pub fn made_song(id: &str) -> Option<MadeSong> {
    store::read(made_songs).unwrap_or_default().into_iter().find(|s| s.id == id)
}

pub fn made_songs(conn: &Connection) -> Result<Vec<MadeSong>> {
    let mut q = conn.prepare(
        "SELECT s.id, s.title, s.audio_sound_id IS NOT NULL,
                (SELECT group_concat(t.text, ', ') FROM song_primed_terms p JOIN terms t ON t.id = p.term_id WHERE p.song_id = s.id)
         FROM songs s WHERE s.origin = 'generated' ORDER BY s.created_at DESC",
    )?;
    let rows = q.query_map([], |r| {
        let words: Option<String> = r.get(3)?;
        Ok(MadeSong {
            id: r.get(0)?,
            title: r.get(1)?,
            sung: r.get(2)?,
            words: words.map(|w| w.split(", ").map(String::from).collect()).unwrap_or_default(),
        })
    })?;
    rows.collect()
}

/// Words to sing about: familiar ones that need the most help first, then a
/// few mastered ones to keep them fresh. (id, text)
pub fn pick_words(conn: &Connection, seed: u64) -> Result<Vec<(String, String)>> {
    let mut q = conn.prepare(
        "SELECT t.id, t.text FROM term_progress p JOIN terms t ON t.id = p.term_id
         WHERE p.status = ?1 AND t.type = 'word'
         ORDER BY p.understanding_points ASC, (abs(random()) % 7) LIMIT ?2",
    )?;
    let mut words: Vec<(String, String)> = q
        .query_map(params!["familiar", 9i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    let more = 12usize.saturating_sub(words.len()).min(4).max(2);
    words.extend(q.query_map(params!["mastered", more as i64], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>>>()?);
    let _ = seed;
    Ok(words)
}

/// What the story writer is asked.
pub fn lyrics_prompt(words: &[String]) -> (String, String) {
    let system = "Sei un autore di canzoni pop italiane per chi impara l'italiano. \
                  Scrivi in italiano semplice (livello A2), frasi corte, niente inglese."
        .to_string();
    let user = format!(
        "Scrivi una canzone breve con queste parole: {}.\n\
         Usa ogni parola almeno una volta. Struttura: Strofa (4 righe), Ritornello (4 righe), Strofa (4 righe), Ritornello.\n\
         Prima riga: Titolo: <titolo>. Poi solo il testo, una riga per verso, senza note.",
        words.join(", ")
    );
    (system, user)
}

/// The model's answer → (title, lines). Drops thinking, labels and notes.
pub fn parse_song(answer: &str) -> (String, Vec<String>) {
    let text = match answer.rfind("</think>") {
        Some(at) => &answer[at + "</think>".len()..],
        None => answer,
    };
    let mut title = String::new();
    let mut lines = Vec::new();
    for raw in text.lines() {
        let line = raw.trim().trim_matches('*').trim();
        if line.is_empty() {
            if lines.last().is_some_and(|l: &String| !l.is_empty()) {
                lines.push(String::new());
            }
            continue;
        }
        let lower = line.to_lowercase();
        if let Some(rest) = lower.strip_prefix("titolo:") {
            title = line[line.len() - rest.len()..].trim().trim_matches('"').to_string();
            continue;
        }
        // section labels: "Strofa 1:", "[Ritornello]", "(Ritornello)"
        let label = lower.trim_matches(|c| c == '[' || c == ']' || c == '(' || c == ')' || c == ':');
        if ["strofa", "ritornello", "verse", "chorus", "bridge", "ponte"].iter().any(|w| label.starts_with(w)) && line.len() < 20 {
            if lines.last().is_some_and(|l: &String| !l.is_empty()) {
                lines.push(String::new());
            }
            continue;
        }
        lines.push(line.to_string());
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    if title.is_empty() {
        title = lines.iter().find(|l| !l.is_empty()).cloned().unwrap_or_else(|| "La mia canzone".into());
    }
    (title, lines)
}

/// Save a written song (no sound yet); its words are linked like any song's.
pub fn save_written(title: &str, lines: &[String], words: &[(String, String)]) -> Option<String> {
    let id = format!("gen-{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    store::write(|tx| {
        let at: String = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO songs (id, title, artist, origin, folder, created_at) VALUES (?1, ?2, 'The Italian App', 'generated', ?3, ?4)",
            params![id, title, format!("media/music/{id}/"), at],
        )?;
        for (term, _) in words {
            tx.execute(
                "INSERT OR IGNORE INTO song_primed_terms (song_id, term_id, reason) VALUES (?1, ?2, 'exposure')",
                params![id, term],
            )?;
        }
        Ok(())
    })?;
    let lyrics = crate::songs::Lyrics {
        lines: lines.iter().map(|t| crate::songs::Line { ms: None, text: t.clone() }).collect(),
        source: "written".into(),
    };
    crate::songs::save_lyrics(&id, &lyrics).ok()?;
    Some(id)
}

pub fn delete_made(id: &str) {
    store::write(|tx| {
        crate::music_library::forget_song(tx, id)?;
        tx.execute("DELETE FROM media_terms WHERE media_type = 'song' AND media_id = ?1", params![id])?;
        tx.execute("DELETE FROM songs WHERE id = ?1 AND origin = 'generated'", params![id])?;
        Ok(())
    });
}

/// Send the lyrics to the singer (MiniMax Music on fal). Not switched on yet:
/// no money is spent anywhere in the app today.
///
/// When it is: POST https://queue.fal.run/fal-ai/minimax-music/... with
/// header `Authorization: Key <fal key>` and the lyrics + a style prompt,
/// poll the request until it's done, download the MP3 into
/// media/music/<id>/song.mp3, add a 'song_audio' sound and set the song's
/// audio_sound_id. Check fal's live docs and price first.
pub fn sing(_id: &str) -> Result<(), String> {
    Err("singing isn't switched on yet".into())
}

// ---------- the fal key ----------

fn key_file() -> Option<PathBuf> {
    app_data_dir().map(|d| d.join("private").join("fal_key"))
}

pub fn fal_key() -> Option<String> {
    let k = std::fs::read_to_string(key_file()?).ok()?;
    let k = k.trim().to_string();
    (!k.is_empty()).then_some(k)
}

pub fn save_fal_key(key: &str) -> Result<(), String> {
    let path = key_file().ok_or("no app folder")?;
    std::fs::create_dir_all(path.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    std::fs::write(&path, key.trim()).map_err(|e| e.to_string())
}

pub fn forget_fal_key() {
    if let Some(p) = key_file() {
        let _ = std::fs::remove_file(p);
    }
}

/// "fal-…1234": enough to recognise it, never the whole key.
pub fn masked(key: &str) -> String {
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("…{tail}")
}

// ---------- on screen ----------

#[derive(Clone, PartialEq)]
enum Writing {
    Idle,
    Busy,
    Failed(String),
}

/// The "Made for you" tab.
#[component]
pub fn MadeForYou() -> Element {
    let theme = use_theme();
    let settings = use_settings();
    let manager = use_model_manager();
    let mut list = use_signal(|| store::read(made_songs).unwrap_or_default());
    let mut writing = use_signal(|| Writing::Idle);
    let mut reading = use_signal(|| None::<MadeSong>);
    let mut has_key = use_signal(|| fal_key().is_some());
    let mut song_paid = use_signal(|| 0u32);

    let story_settings = settings.read().models.get(ModelKind::Stories).clone();
    let needs_writer = crate::downloads::needs_download(ModelKind::Stories, &story_settings);

    if let Some(song) = reading() {
        return rsx! {
            ReadSong {
                song,
                has_key: has_key(),
                on_close: move |_| {
                    reading.set(None);
                    list.set(store::read(made_songs).unwrap_or_default());
                },
            }
        };
    }

    let write = move |paid: u32| {
        song_paid.set(paid);
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(1);
        let words = store::read(|c| pick_words(c, seed)).unwrap_or_default();
        if words.len() < 4 {
            crate::shop::refund(crate::shop::Item::SongWriting, paid);
            writing.set(Writing::Failed(theme.t("Learn a few more words first: a song needs at least 4 familiar words.").to_string()));
        } else {
        writing.set(Writing::Busy);
        let manager = manager.clone();
        let cfg = story_settings.clone();
        spawn(async move {
            let texts: Vec<String> = words.iter().map(|(_, t)| t.clone()).collect();
            let (system, user) = lyrics_prompt(&texts);
            manager.load(ModelKind::Stories, cfg);
            match manager.generate_story(system, user, String::new(), 700, seed as u32).await {
                Ok(answer) => {
                    let (title, lines) = parse_song(&answer);
                    if lines.iter().filter(|l| !l.is_empty()).count() < 4 {
                        crate::shop::refund(crate::shop::Item::SongWriting, *song_paid.peek());
                        writing.set(Writing::Failed("the writer's song came out too short".into()));
                    } else if save_written(&title, &lines, &words).is_some() {
                        writing.set(Writing::Idle);
                        list.set(store::read(made_songs).unwrap_or_default());
                        crate::sfx::play(crate::sfx::Cue::Reveal);
                    } else {
                        crate::shop::refund(crate::shop::Item::SongWriting, *song_paid.peek());
                        writing.set(Writing::Failed("couldn't save the song".into()));
                    }
                }
                Err(e) => {
                    crate::shop::refund(crate::shop::Item::SongWriting, *song_paid.peek());
                    writing.set(Writing::Failed(e));
                }
            }
        });
        }
    };

    let songs = list();
    let busy = writing() == Writing::Busy;
    let write_label = if busy { theme.t("Writing your song…") } else { theme.t("Write me a song") };
    let problem = match writing() {
        Writing::Failed(e) => Some(theme.t("The song didn't come out: {e}").replace("{e}", &e)),
        _ => None,
    };

    rsx! {
        div { class: format!("flex flex-col gap-4 {}", theme.text()),
            div { class: "rounded-2xl p-4 flex flex-col gap-2 bg-gradient-to-br from-pink-500/20 to-purple-600/20 border border-pink-400/30",
                div { class: "flex items-center gap-2",
                    WandSparkles { class: "size-5 text-pink-300" }
                    span { class: "font-bold", {theme.t("Songs made from your words")} }
                }
                p { class: format!("text-sm {}", theme.muted()),
                    {theme.t("The story writer turns words you're learning into a short Italian song. Read it with emoji hints now; singing comes later.")}
                }
                if needs_writer {
                    Button {
                        label: theme.t("Get the story writer"),
                        icon: rsx! { Download { class: "size-4" } },
                        tone: Tone::Pink,
                        full_width: true,
                        onclick: move |_| crate::downloads::open_settings_at(ModelKind::Stories),
                    }
                } else {
                    if busy {
                        Button {
                            label: write_label,
                            icon: rsx! { Sparkles { class: "size-4" } },
                            tone: Tone::Pink,
                            full_width: true,
                            disabled: true,
                        }
                    } else {
                        crate::shop::PayButton {
                            item: crate::shop::Item::SongWriting,
                            label: write_label,
                            tone: Tone::Pink,
                            on_paid: write,
                        }
                    }
                }
                if let Some(p) = problem {
                    p { class: "text-sm text-red-400", "{p}" }
                }
            }

            FalKeyCard { has_key: has_key(), on_change: move |v: bool| has_key.set(v) }

            if songs.is_empty() {
                p { class: format!("text-sm text-center py-4 {}", theme.muted()), {theme.t("No songs yet. Write your first one!")} }
            }
            for song in songs {
                button {
                    key: "{song.id}",
                    class: format!("w-full flex items-center gap-3 rounded-2xl px-3 py-3 text-left {}", theme.surface()),
                    onclick: {
                        let s = song.clone();
                        move |_| reading.set(Some(s.clone()))
                    },
                    span { class: format!("size-10 shrink-0 rounded-xl flex items-center justify-center {}", theme.tone(Tone::Pink).soft),
                        Music { class: "size-5" }
                    }
                    span { class: "flex-1 min-w-0 flex flex-col",
                        span { class: "font-semibold truncate", "{song.title}" }
                        span { class: format!("text-xs truncate {}", theme.muted()), {song.words.join(" · ")} }
                    }
                }
            }
        }
    }
}

/// Paste, see (masked) and remove the fal key.
#[component]
fn FalKeyCard(has_key: bool, on_change: EventHandler<bool>) -> Element {
    let theme = use_theme();
    let mut editing = use_signal(|| false);
    let mut typed = use_signal(String::new);
    let shown = fal_key().map(|k| masked(&k)).unwrap_or_default();
    let line = if has_key {
        theme.t("Your fal key is saved on this phone ({k}). It isn't used yet.").replace("{k}", &shown)
    } else {
        theme.t("Later, songs are sung by MiniMax on fal (about $0.15 a song). Paste your fal key here when you're ready; nothing is charged until singing is switched on.").to_string()
    };
    let input_class = format!("flex-1 h-11 rounded-xl border px-3 text-sm outline-none {} {} {}", theme.deep(), theme.line(), theme.text());

    rsx! {
        div { class: format!("rounded-2xl p-4 flex flex-col gap-2 border {} {}", theme.surface(), theme.line()),
            div { class: "flex items-center gap-2",
                Key { class: "size-4" }
                span { class: "font-bold text-sm", {theme.t("Singer (fal key)")} }
            }
            p { class: format!("text-xs {}", theme.muted()), "{line}" }
            if editing() {
                div { class: "flex gap-2",
                    input {
                        class: input_class,
                        r#type: "password",
                        autocomplete: "off",
                        placeholder: "fal key",
                        value: typed(),
                        oninput: move |e| typed.set(e.value()),
                    }
                    Button {
                        label: theme.t("Save"),
                        size: Size::Sm,
                        disabled: typed().trim().len() < 10,
                        onclick: move |_| {
                            if save_fal_key(&typed()).is_ok() {
                                typed.set(String::new());
                                editing.set(false);
                                on_change.call(true);
                            }
                        },
                    }
                    button { class: "p-2", onclick: move |_| editing.set(false), X { class: "size-4" } }
                }
            } else if has_key {
                Button {
                    label: theme.t("Remove the key"),
                    icon: rsx! { Trash2 { class: "size-4" } },
                    variant: ButtonVariant::Ghost,
                    size: Size::Sm,
                    onclick: move |_| {
                        forget_fal_key();
                        on_change.call(false);
                    },
                }
            } else {
                Button {
                    label: theme.t("Paste a fal key"),
                    icon: rsx! { Key { class: "size-4" } },
                    variant: ButtonVariant::Outline,
                    size: Size::Sm,
                    onclick: move |_| editing.set(true),
                }
            }
        }
    }
}

/// A written song: its lyrics with emoji hints, the words it's built on.
#[component]
pub fn ReadSong(song: MadeSong, has_key: bool, on_close: EventHandler<()>) -> Element {
    let theme = use_theme();
    let lines: Vec<String> = crate::songs::load_lyrics(&song.id).map(|l| l.lines.into_iter().map(|x| x.text).collect()).unwrap_or_default();
    let hints = crate::songs::line_pictures(&lines);
    let mut note = use_signal(|| None::<String>);
    let mut confirm = use_signal(|| false);
    let rows: Vec<(usize, String, String)> = lines.iter().cloned().zip(hints).enumerate().map(|(i, (l, h))| (i, l, h)).collect();
    let words_line = song.words.join(" · ");
    let sing_id = song.id.clone();
    let (like_id, add_id) = (song.id.clone(), song.id.clone());
    let liked = store::read(|c| Ok(crate::music_library::liked_ids(c).contains(&song.id))).unwrap_or(false);
    let delete_id = song.id.clone();
    let delete_label = if confirm() { theme.t("Tap again to delete") } else { theme.t("Delete this song") };
    let sing_hint = if has_key { theme.t("Singing isn't switched on yet.") } else { theme.t("Singing needs a fal key, and isn't switched on yet.") };

    rsx! {
        div { class: format!("fixed inset-0 z-50 overflow-y-auto {} {}", theme.bg(), theme.text()),
            ScreenHeader { title: song.title.clone(), kicker: theme.t("Made for you"), size: Size::Sm, sticky: true, on_back: move |_| on_close.call(()) }
            div { class: "px-6 pb-28 flex flex-col gap-4 text-center",
                div { class: "flex items-center justify-center gap-2",
                    p { class: format!("text-xs {}", theme.muted()), "{words_line}" }
                    crate::music_library::LikeButton { song_id: like_id, liked }
                    crate::music_library::AddToPlaylist { song_id: add_id }
                }
                for (i , line , hint) in rows {
                    if line.is_empty() {
                        div { key: "{i}", class: "h-3" }
                    } else {
                        div { key: "{i}", class: "flex flex-col items-center gap-1",
                            p { class: "text-lg font-semibold", "{line}" }
                            if !hint.is_empty() {
                                p { class: "text-base tracking-widest opacity-70", "{hint}" }
                            }
                        }
                    }
                }
                Button {
                    label: theme.t("Make it sing"),
                    icon: rsx! { Music { class: "size-4" } },
                    tone: Tone::Pink,
                    full_width: true,
                    onclick: move |_| {
                        if let Err(e) = sing(&sing_id) {
                            note.set(Some(format!("{sing_hint} ({e})")));
                        }
                    },
                }
                if let Some(n) = note() {
                    p { class: format!("text-sm {}", theme.muted()), "{n}" }
                }
                Button {
                    label: delete_label,
                    icon: rsx! { Trash2 { class: "size-4" } },
                    variant: ButtonVariant::Ghost,
                    full_width: true,
                    onclick: move |_| {
                        if confirm() {
                            delete_made(&delete_id);
                            on_close.call(());
                        } else {
                            confirm.set(true);
                        }
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_written_song() {
        let answer = "<think>plan…</think>\nTitolo: \"Il mare\"\n\n**Strofa 1:**\nVado al mare\nCon il sole\n\n[Ritornello]\nCanto forte\nSono felice\n";
        let (title, lines) = parse_song(answer);
        assert_eq!(title, "Il mare");
        assert_eq!(lines, vec!["Vado al mare", "Con il sole", "", "Canto forte", "Sono felice"]);
        assert_eq!(masked("fal-abcdefgh1234"), "…1234");
    }
}
