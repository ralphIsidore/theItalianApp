//! Music as one library: likes, playlists and the All / Playlists / Made for
//! you / Imported switch.
//!
//! * Liked songs: a heart on any song (yours or made for you). "Liked" is
//!   the first playlist.
//! * Playlists: make, rename, delete; add a song from its row (+), remove it
//!   from the playlist's page; "Play all" plays it through (auto-next).
//! * The switch at the top of Music remembers the last view (meta
//!   `music_view`); each song in "All" carries a tag of where it came from.
//!
//! Tables (made on first use, never dropped): song_likes, playlists,
//! playlist_songs.

use std::collections::HashSet;

use dioxus::prelude::*;
use icons::{ChevronLeft, Heart, Library, Pencil, Play, Plus, Trash2, X};
use rusqlite::{params, Connection, OptionalExtension, Result, Transaction};

use crate::components::*;
use crate::songs::{self, Song};
use crate::store;

// ---------- tables ----------

const TABLES: &str = "
CREATE TABLE IF NOT EXISTS song_likes (
  song_id  TEXT PRIMARY KEY,
  liked_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS playlists (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS playlist_songs (
  playlist_id TEXT NOT NULL,
  song_id     TEXT NOT NULL,
  position    INTEGER NOT NULL,
  PRIMARY KEY (playlist_id, song_id)
);
CREATE INDEX IF NOT EXISTS playlist_songs_by_song ON playlist_songs(song_id);
";

/// Make the tables if they aren't there yet (safe to call any time).
pub fn ensure(tx: &Transaction) -> Result<()> {
    tx.execute_batch(TABLES)
}

/// A song is going away: take it out of likes and playlists.
pub fn forget_song(tx: &Transaction, id: &str) -> Result<()> {
    ensure(tx)?;
    tx.execute("DELETE FROM song_likes WHERE song_id = ?1", params![id])?;
    tx.execute("DELETE FROM playlist_songs WHERE song_id = ?1", params![id])?;
    Ok(())
}

fn now(tx: &Transaction) -> Result<String> {
    tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))
}

// ---------- likes ----------

pub fn liked_ids(conn: &Connection) -> HashSet<String> {
    let found = conn.prepare("SELECT song_id FROM song_likes").and_then(|mut q| {
        q.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<HashSet<String>>>()
    });
    found.unwrap_or_default()
}

/// Mark which songs are liked.
pub fn with_likes(conn: &Connection, mut list: Vec<Song>) -> Vec<Song> {
    let liked = liked_ids(conn);
    for s in list.iter_mut() {
        s.liked = liked.contains(&s.id);
    }
    list
}

/// Like or unlike; returns the new state.
pub fn toggle_like(id: &str) -> bool {
    store::write(|tx| {
        ensure(tx)?;
        let was: Option<String> =
            tx.query_row("SELECT song_id FROM song_likes WHERE song_id = ?1", params![id], |r| r.get(0)).optional()?;
        if was.is_some() {
            tx.execute("DELETE FROM song_likes WHERE song_id = ?1", params![id])?;
            Ok(false)
        } else {
            let at = now(tx)?;
            tx.execute("INSERT INTO song_likes (song_id, liked_at) VALUES (?1, ?2)", params![id, at])?;
            Ok(true)
        }
    })
    .unwrap_or(false)
}

// ---------- playlists ----------

#[derive(Clone, PartialEq, Debug)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub count: u32,
}

/// The built-in "Liked" list's id.
pub const LIKED: &str = "liked";

pub fn playlists(conn: &Connection) -> Vec<Playlist> {
    let found = conn
        .prepare(
            "SELECT p.id, p.name, (SELECT COUNT(*) FROM playlist_songs s WHERE s.playlist_id = p.id)
             FROM playlists p ORDER BY p.created_at",
        )
        .and_then(|mut q| {
            q.query_map([], |r| Ok(Playlist { id: r.get(0)?, name: r.get(1)?, count: r.get::<_, i64>(2)? as u32 }))?
                .collect::<Result<Vec<_>>>()
        });
    found.unwrap_or_default()
}

pub fn create_playlist(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let id = format!("pl-{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    store::write(|tx| {
        ensure(tx)?;
        let at = now(tx)?;
        tx.execute("INSERT INTO playlists (id, name, created_at) VALUES (?1, ?2, ?3)", params![id, name, at])?;
        Ok(())
    })?;
    Some(id)
}

pub fn rename_playlist(id: &str, name: &str) {
    let name = name.trim().to_string();
    if name.is_empty() {
        return;
    }
    store::write(|tx| {
        ensure(tx)?;
        tx.execute("UPDATE playlists SET name = ?1 WHERE id = ?2", params![name, id])?;
        Ok(())
    });
}

pub fn delete_playlist(id: &str) {
    store::write(|tx| {
        ensure(tx)?;
        tx.execute("DELETE FROM playlist_songs WHERE playlist_id = ?1", params![id])?;
        tx.execute("DELETE FROM playlists WHERE id = ?1", params![id])?;
        Ok(())
    });
}

/// Add a song at the end of a playlist (no doubles).
pub fn add_to_playlist(playlist: &str, song: &str) -> bool {
    store::write(|tx| {
        ensure(tx)?;
        let next: i64 =
            tx.query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM playlist_songs WHERE playlist_id = ?1", params![playlist], |r| r.get(0))?;
        let n = tx.execute(
            "INSERT OR IGNORE INTO playlist_songs (playlist_id, song_id, position) VALUES (?1, ?2, ?3)",
            params![playlist, song, next],
        )?;
        Ok(n > 0)
    })
    .unwrap_or(false)
}

pub fn remove_from_playlist(playlist: &str, song: &str) {
    if playlist == LIKED {
        if store::read(|c| Ok(liked_ids(c).contains(song))).unwrap_or(false) {
            toggle_like(song);
        }
        return;
    }
    store::write(|tx| {
        ensure(tx)?;
        tx.execute("DELETE FROM playlist_songs WHERE playlist_id = ?1 AND song_id = ?2", params![playlist, song])?;
        Ok(())
    });
}

/// A playlist's songs, in order ("liked": newest like first).
pub fn playlist_songs(conn: &Connection, playlist: &str) -> Vec<Song> {
    let all = with_likes(conn, songs::all_songs(conn).unwrap_or_default());
    let order: Vec<String> = if playlist == LIKED {
        conn.prepare("SELECT song_id FROM song_likes ORDER BY liked_at DESC")
            .and_then(|mut q| q.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>>>())
            .unwrap_or_default()
    } else {
        conn.prepare("SELECT song_id FROM playlist_songs WHERE playlist_id = ?1 ORDER BY position")
            .and_then(|mut q| q.query_map(params![playlist], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>>>())
            .unwrap_or_default()
    };
    order.iter().filter_map(|id| all.iter().find(|s| &s.id == id).cloned()).collect()
}

// ---------- the view switch ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    All,
    Playlists,
    Made,
    Imported,
}

impl View {
    fn key(self) -> &'static str {
        match self {
            View::All => "all",
            View::Playlists => "playlists",
            View::Made => "made",
            View::Imported => "imported",
        }
    }
    fn from_key(k: &str) -> View {
        match k {
            "playlists" => View::Playlists,
            "made" => View::Made,
            "imported" => View::Imported,
            _ => View::All,
        }
    }
}

pub fn saved_view() -> View {
    store::read(|c| c.query_row("SELECT value FROM meta WHERE key = 'music_view'", [], |r| r.get::<_, String>(0)).optional())
        .flatten()
        .map(|k| View::from_key(&k))
        .unwrap_or(View::All)
}

pub fn save_view(v: View) {
    store::write(|tx| {
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('music_view', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![v.key()],
        )?;
        Ok(())
    });
}

/// All · Playlists · Made for you · Imported
#[component]
pub fn ViewSwitch(view: Signal<View>) -> Element {
    let theme = use_theme();
    let on = "flex-1 py-2 rounded-xl text-xs font-bold bg-pink-500 text-white";
    let off = format!("flex-1 py-2 rounded-xl text-xs font-semibold {}", theme.muted());
    let options = [
        (View::All, theme.t("All")),
        (View::Playlists, theme.t("Playlists")),
        (View::Made, theme.t("Made for you")),
        (View::Imported, theme.t("Imported")),
    ];
    rsx! {
        div { class: format!("flex gap-1 p-1 rounded-2xl {}", theme.surface()),
            for (v , label) in options {
                button {
                    key: "{v.key()}",
                    class: if view() == v { on.to_string() } else { off.clone() },
                    onclick: move |_| {
                        view.set(v);
                        save_view(v);
                    },
                    "{label}"
                }
            }
        }
    }
}

// ---------- rows ----------

/// The heart.
#[component]
pub fn LikeButton(song_id: String, liked: bool) -> Element {
    let mut on = use_signal(|| liked);
    // colours inline, so they show even if the style sheet hasn't been rebuilt
    let style = if on() {
        "color: #ec4899; fill: #ec4899; transform: scale(1.15); transition: transform 150ms"
    } else {
        "color: currentColor; fill: none; opacity: 0.55; transition: transform 150ms"
    };
    rsx! {
        button {
            class: "p-2 shrink-0",
            "aria-pressed": if on() { "true" } else { "false" },
            onclick: move |e| {
                e.stop_propagation();
                let now = toggle_like(&song_id);
                on.set(now);
                crate::sfx::play(if now { crate::sfx::Cue::Correct } else { crate::sfx::Cue::Tap });
            },
            style { ".lb-on svg {{ fill: #ec4899; stroke: #ec4899; }}" }
            span { class: if on() { "lb-on" } else { "" }, style: "{style}", Heart { class: "size-5" } }
        }
    }
}

/// "+": add this song to a playlist (or a new one).
#[component]
pub fn AddToPlaylist(song_id: String) -> Element {
    let theme = use_theme();
    let mut open = use_signal(|| false);
    let mut name = use_signal(String::new);
    let mut done = use_signal(|| None::<String>);
    let lists = if open() { store::read(|c| Ok(playlists(c))).unwrap_or_default() } else { Vec::new() };
    let input_class = format!("flex-1 h-10 rounded-xl border px-3 text-sm outline-none {} {} {}", theme.deep(), theme.line(), theme.text());
    let new_song = song_id.clone();

    rsx! {
        button {
            class: "p-2 shrink-0 opacity-60",
            onclick: move |e| {
                e.stop_propagation();
                done.set(None);
                open.set(true);
            },
            Plus { class: "size-5" }
        }
        if open() {
            div {
                class: "fixed inset-0 bg-black/60 flex items-end",
                style: "z-index: 70",
                onclick: move |_| open.set(false),
                div {
                    class: format!("w-full rounded-t-3xl p-4 pb-10 flex flex-col gap-2 {} {}", theme.bg(), theme.text()),
                    onclick: move |e| e.stop_propagation(),
                    div { class: "flex items-center",
                        span { class: "font-bold flex-1", {theme.t("Add to a playlist")} }
                        button { class: "p-2", onclick: move |_| open.set(false), X { class: "size-5" } }
                    }
                    if let Some(line) = done() {
                        p { class: format!("text-sm font-semibold {}", theme.tone(Tone::Green).fg), "{line}" }
                    }
                    for list in lists {
                        button {
                            key: "{list.id}",
                            class: format!("w-full flex items-center gap-3 rounded-2xl px-3 py-3 text-left {}", theme.surface()),
                            onclick: {
                                let (pid, pname, sid) = (list.id.clone(), list.name.clone(), song_id.clone());
                                move |_| {
                                    let added = add_to_playlist(&pid, &sid);
                                    let line = if added { theme.t("Added to {p}") } else { theme.t("Already in {p}") };
                                    done.set(Some(line.replace("{p}", &pname)));
                                }
                            },
                            Library { class: "size-5" }
                            span { class: "flex-1 truncate", "{list.name}" }
                        }
                    }
                    div { class: "flex gap-2 pt-2",
                        input {
                            class: input_class,
                            r#type: "text",
                            placeholder: theme.t("New playlist name"),
                            value: name(),
                            oninput: move |e| name.set(e.value()),
                        }
                        Button {
                            label: theme.t("Create"),
                            size: Size::Sm,
                            disabled: name().trim().is_empty(),
                            onclick: move |_| {
                                if let Some(pid) = create_playlist(&name()) {
                                    add_to_playlist(&pid, &new_song);
                                    done.set(Some(theme.t("Added to {p}").replace("{p}", &name())));
                                    name.set(String::new());
                                }
                            },
                        }
                    }
                }
            }
        }
    }
}

/// One song in All or a playlist: tap plays it (or opens its lyrics if it
/// isn't sung yet), with its tag, heart and +.
#[component]
pub fn LibraryRow(song: Song, on_open: EventHandler<Song>, on_remove: Option<EventHandler<String>>) -> Element {
    let theme = use_theme();
    let tag = if song.origin == "generated" { theme.t("Made for you") } else { theme.t("Imported") };
    let tag_class = if song.origin == "generated" { "text-[10px] px-1.5 py-0.5 rounded-md bg-purple-500/20 text-purple-300" } else { "text-[10px] px-1.5 py-0.5 rounded-md bg-sky-500/20 text-sky-300" };
    let sub = match (&song.artist, song.playable()) {
        (_, false) => theme.t("Lyrics only, not sung yet").to_string(),
        (Some(a), true) => a.clone(),
        (None, true) => song.folder_name.clone(),
    };
    let (like_id, add_id, remove_id) = (song.id.clone(), song.id.clone(), song.id.clone());
    let liked = song.liked;
    let title = song.title.clone();
    let here = now_playing(&song.id);
    let row_class = row_class(&theme, here);
    rsx! {
        style { {PLAYING_CSS} }
        div { class: row_class,
            if let Some(playing) = here {
                PlayingBars { playing }
            }
            button {
                class: "flex-1 min-w-0 flex items-center gap-3 py-1 text-left",
                onclick: move |_| on_open.call(song.clone()),
                span { class: "flex-1 min-w-0 flex flex-col",
                    span { class: "font-semibold truncate", "{title}" }
                    span { class: "flex items-center gap-1.5 min-w-0",
                        span { class: tag_class, "{tag}" }
                        span { class: format!("text-xs truncate {}", theme.muted()), "{sub}" }
                    }
                }
            }
            LikeButton { song_id: like_id, liked }
            AddToPlaylist { song_id: add_id }
            if let Some(remove) = on_remove {
                button {
                    class: "p-2 shrink-0 opacity-50",
                    onclick: move |_| remove.call(remove_id.clone()),
                    X { class: "size-4" }
                }
            }
        }
    }
}

/// Is this the song in the player? Some(playing) if so (false = paused).
/// Reading the player's signals makes the row update when the song changes.
pub fn now_playing(id: &str) -> Option<bool> {
    let now = crate::music_player::NOW();
    let state = crate::music_player::STATE();
    now.filter(|s| s.id == id).map(|_| state.playing)
}

/// A row's look: the song in the player glows pink.
pub fn row_class(theme: &Theme, here: Option<bool>) -> String {
    match here {
        Some(_) => "w-full flex items-center gap-1 rounded-2xl pl-2 pr-1 py-1 border-2 border-pink-500 bg-pink-500/15".to_string(),
        None => format!("w-full flex items-center gap-1 rounded-2xl pl-3 pr-1 py-1 border-2 border-transparent {}", theme.surface()),
    }
}

/// Three little bars that bounce while it plays (still when paused).
#[component]
pub fn PlayingBars(playing: bool) -> Element {
    let class = if playing { "pb-bars pb-on" } else { "pb-bars" };
    rsx! {
        span { class: class, style: "color: #ec4899",
            span {}
            span {}
            span {}
        }
    }
}

pub const PLAYING_CSS: &str = r#"
.pb-bars { display: inline-flex; align-items: flex-end; gap: 2px; width: 16px; height: 16px; flex-shrink: 0; }
.pb-bars span { width: 4px; height: 40%; background: currentColor; border-radius: 1px; }
.pb-on span { animation: pb-bounce 0.9s ease-in-out infinite; }
.pb-on span:nth-child(2) { animation-delay: 0.2s; }
.pb-on span:nth-child(3) { animation-delay: 0.4s; }
@keyframes pb-bounce { 0%, 100% { height: 25%; } 50% { height: 100%; } }
"#;

// ---------- views ----------

/// Play `song` from within `list`, so the next one follows by itself.
pub fn play_from(list: &[Song], song: Song) {
    let playable: Vec<Song> = list.iter().filter(|s| s.playable()).cloned().collect();
    crate::music_player::play_queue(playable, &song.id);
}

/// Everything, mixed, with a search.
#[component]
pub fn AllSongs(on_lyrics: EventHandler<String>) -> Element {
    let theme = use_theme();
    let mut query = use_signal(String::new);
    let all = store::read(|c| Ok(with_likes(c, songs::all_songs(c).unwrap_or_default()))).unwrap_or_default();
    let q = query().to_lowercase();
    let shown: Vec<Song> = all
        .into_iter()
        .filter(|s| q.is_empty() || s.title.to_lowercase().contains(&q) || s.artist.as_deref().unwrap_or("").to_lowercase().contains(&q))
        .collect();
    let list = shown.clone();
    let count = theme.t("{n} songs").replace("{n}", &shown.len().to_string());
    rsx! {
        div { class: "flex flex-col gap-2",
            input {
                class: format!("w-full h-11 rounded-2xl border px-4 text-sm outline-none {} {} {}", theme.deep(), theme.line(), theme.text()),
                r#type: "search",
                placeholder: theme.t("Search songs"),
                value: query(),
                oninput: move |e| query.set(e.value()),
            }
            p { class: format!("text-xs {}", theme.muted()), "{count}" }
            for song in shown {
                LibraryRow {
                    key: "{song.id}",
                    song: song.clone(),
                    on_open: {
                        let list = list.clone();
                        move |s: Song| if s.playable() { play_from(&list, s) } else { on_lyrics.call(s.id.clone()) }
                    },
                }
            }
        }
    }
}

/// Liked first, then your playlists; open one to play it through.
#[component]
pub fn PlaylistsView(on_lyrics: EventHandler<String>) -> Element {
    let theme = use_theme();
    let mut open = use_signal(|| None::<(String, String)>);
    let mut name = use_signal(String::new);
    let mut tick = use_signal(|| 0u32);
    let _ = tick();
    let liked_count = store::read(|c| Ok(liked_ids(c).len())).unwrap_or(0);
    let lists = store::read(|c| Ok(playlists(c))).unwrap_or_default();

    if let Some((id, title)) = open() {
        return rsx! {
            PlaylistPage {
                id,
                title,
                on_lyrics,
                on_close: move |_| {
                    open.set(None);
                    tick.set(tick() + 1);
                },
            }
        };
    }
    let liked_line = theme.t("{n} songs").replace("{n}", &liked_count.to_string());
    let input_class = format!("flex-1 h-11 rounded-xl border px-3 text-sm outline-none {} {} {}", theme.deep(), theme.line(), theme.text());
    rsx! {
        div { class: "flex flex-col gap-2",
            button {
                class: "w-full flex items-center gap-3 rounded-2xl px-3 py-3 text-left bg-gradient-to-r from-pink-500/25 to-purple-500/20 border border-pink-400/30",
                onclick: move |_| open.set(Some((LIKED.to_string(), theme.t("Liked songs").to_string()))),
                span { class: "size-10 rounded-xl flex items-center justify-center bg-pink-500 text-white", Heart { class: "size-5 fill-white" } }
                span { class: "flex-1 flex flex-col",
                    span { class: "font-bold", {theme.t("Liked songs")} }
                    span { class: format!("text-xs {}", theme.muted()), "{liked_line}" }
                }
            }
            for list in lists {
                button {
                    key: "{list.id}",
                    class: format!("w-full flex items-center gap-3 rounded-2xl px-3 py-3 text-left {}", theme.surface()),
                    onclick: {
                        let (id, n) = (list.id.clone(), list.name.clone());
                        move |_| open.set(Some((id.clone(), n.clone())))
                    },
                    span { class: format!("size-10 rounded-xl flex items-center justify-center {}", theme.tone(Tone::Purple).soft), Library { class: "size-5" } }
                    span { class: "flex-1 flex flex-col min-w-0",
                        span { class: "font-semibold truncate", "{list.name}" }
                        span { class: format!("text-xs {}", theme.muted()), {theme.t("{n} songs").replace("{n}", &list.count.to_string())} }
                    }
                }
            }
            div { class: "flex gap-2 pt-2",
                input {
                    class: input_class,
                    r#type: "text",
                    placeholder: theme.t("New playlist name"),
                    value: name(),
                    oninput: move |e| name.set(e.value()),
                }
                Button {
                    label: theme.t("Create"),
                    icon: rsx! { Plus { class: "size-4" } },
                    size: Size::Sm,
                    disabled: name().trim().is_empty(),
                    onclick: move |_| {
                        create_playlist(&name());
                        name.set(String::new());
                        tick.set(tick() + 1);
                    },
                }
            }
        }
    }
}

#[component]
fn PlaylistPage(id: String, title: String, on_lyrics: EventHandler<String>, on_close: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut tick = use_signal(|| 0u32);
    let _ = tick();
    let mut renaming = use_signal(|| false);
    let mut new_name = use_signal(|| title.clone());
    let mut confirm = use_signal(|| false);
    let list = store::read(|c| Ok(playlist_songs(c, &id))).unwrap_or_default();
    let is_liked = id == LIKED;
    let play_all_list = list.clone();
    let (rename_id, delete_id, remove_from) = (id.clone(), id.clone(), id.clone());
    let delete_label = if confirm() { theme.t("Tap again to delete") } else { theme.t("Delete playlist") };
    let input_class = format!("flex-1 h-11 rounded-xl border px-3 text-sm outline-none {} {} {}", theme.deep(), theme.line(), theme.text());
    let heading = if renaming() { String::new() } else { new_name() };

    rsx! {
        div { class: "flex flex-col gap-3",
            div { class: "flex items-center gap-2",
                button { class: "p-1", onclick: move |_| on_close.call(()), ChevronLeft { class: "size-6" } }
                h2 { class: "text-lg font-bold flex-1 truncate", "{heading}" }
                if !is_liked && !renaming() {
                    button { class: "p-2", onclick: move |_| renaming.set(true), Pencil { class: "size-4" } }
                }
            }
            if renaming() {
                div { class: "flex gap-2",
                    input { class: input_class, r#type: "text", value: new_name(), oninput: move |e| new_name.set(e.value()) }
                    Button {
                        label: theme.t("Save"),
                        size: Size::Sm,
                        onclick: move |_| {
                            rename_playlist(&rename_id, &new_name());
                            renaming.set(false);
                        },
                    }
                }
            }
            if list.iter().any(|s| s.playable()) {
                Button {
                    label: theme.t("Play all"),
                    icon: rsx! { Play { class: "size-4" } },
                    tone: Tone::Pink,
                    full_width: true,
                    onclick: move |_| {
                        if let Some(first) = play_all_list.iter().find(|s| s.playable()).cloned() {
                            play_from(&play_all_list, first);
                        }
                    },
                }
            }
            if list.is_empty() {
                p { class: format!("text-sm text-center py-6 {}", theme.muted()),
                    {if is_liked { theme.t("Tap the heart on any song to add it here.") } else { theme.t("Add songs with the + on any song.") }}
                }
            }
            for song in list.clone() {
                LibraryRow {
                    key: "{song.id}",
                    song: song.clone(),
                    on_open: {
                        let l = list.clone();
                        move |s: Song| if s.playable() { play_from(&l, s) } else { on_lyrics.call(s.id.clone()) }
                    },
                    on_remove: {
                        let pid = remove_from.clone();
                        move |sid: String| {
                            remove_from_playlist(&pid, &sid);
                            tick.set(tick() + 1);
                        }
                    },
                }
            }
            if !is_liked {
                Button {
                    label: delete_label,
                    icon: rsx! { Trash2 { class: "size-4" } },
                    variant: ButtonVariant::Ghost,
                    full_width: true,
                    onclick: move |_| {
                        if confirm() {
                            delete_playlist(&delete_id);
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
