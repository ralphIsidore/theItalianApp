//! Music: your own songs, with lyrics that follow the song.
//!
//! * Library: everything you've added, searchable, by artist.
//! * Add music: finds the folders on the phone that hold music (Music,
//!   Download, …); add a whole folder with one tap. Songs stay where they are.
//! * Player: full screen, lyrics in the middle; the line being sung lights up
//!   and stays centred, and tapping a line jumps there. Lyrics come from the
//!   song's own files or LRCLIB (see songs.rs); plain lyrics can be timed by
//!   tapping along, and any lyrics can be pasted in.
//!
//! The audio plays through Android's own player (music_player.rs), so it keeps
//! going in the background: leave this page, switch apps or turn the screen
//! off. A small bar above the bottom menu shows what's playing.

use dioxus::prelude::*;
use icons::{ChevronLeft, ChevronRight, FileText, FolderPlus, Music, Pause, Play, Plus, RotateCcw, RotateCw, Trash2};

use crate::components::*;
use crate::permissions;
use crate::songs::{self, FoundFolder, Line, Lyrics, Song};

fn load_library() -> Vec<Song> {
    crate::store::read(|c| Ok(crate::music_library::with_likes(c, songs::library(c)?))).unwrap_or_default()
}

fn clock(sec: f64) -> String {
    let s = sec.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Run `work` on a thread and hand its result to `done` on the UI side.
fn in_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, mut done: impl FnMut(T) + 'static) {
    let (tx, mut rx) = futures_channel::mpsc::unbounded::<T>();
    std::thread::spawn(move || {
        let _ = tx.unbounded_send(work());
    });
    spawn(async move {
        use futures_util::StreamExt;
        if let Some(v) = rx.next().await {
            done(v);
        }
    });
}

#[component]
pub fn Musicpage() -> Element {
    let theme = use_theme();
    let mut library = use_signal(load_library);
    let mut adding = use_signal(|| false);
    // a song removed from the player (or stopped): refresh the list
    use_effect(move || {
        let _ = crate::music_player::NOW();
        library.set(load_library());
    });
    let mut query = use_signal(String::new);
    // All · Playlists · Made for you · Imported (music_library.rs), remembered
    let view = use_signal(crate::music_library::saved_view);
    // a Made for you song that isn't sung yet opens as its lyrics
    let mut reading = use_signal(|| None::<crate::song_maker::MadeSong>);
    use_hook(|| {
        crate::store::write(|tx| crate::music_library::ensure(tx));
    });

    if adding() {
        return rsx! {
            AddMusic {
                on_close: move |_| {
                    library.set(load_library());
                    adding.set(false);
                },
            }
        };
    }

    if let Some(song) = reading() {
        return rsx! {
            crate::song_maker::ReadSong {
                song,
                has_key: crate::song_maker::fal_key().is_some(),
                on_close: move |_| reading.set(None),
            }
        };
    }
    let open_lyrics = move |id: String| reading.set(crate::song_maker::made_song(&id));
    let switcher = rsx! {
        crate::music_library::ViewSwitch { view }
    };
    match view() {
        crate::music_library::View::All => {
            return rsx! {
                div { class: format!("flex flex-col gap-4 {}", theme.text()),
                    {switcher}
                    crate::music_library::AllSongs { on_lyrics: open_lyrics }
                }
            };
        }
        crate::music_library::View::Playlists => {
            return rsx! {
                div { class: format!("flex flex-col gap-4 {}", theme.text()),
                    {switcher}
                    crate::music_library::PlaylistsView { on_lyrics: open_lyrics }
                }
            };
        }
        crate::music_library::View::Made => {
            return rsx! {
                div { class: "flex flex-col gap-4",
                    {switcher}
                    crate::song_maker::MadeForYou {}
                }
            };
        }
        crate::music_library::View::Imported => {}
    }

    let all = library();
    let q = query().to_lowercase();
    let shown: Vec<Song> = all
        .iter()
        .filter(|s| {
            q.is_empty()
                || s.title.to_lowercase().contains(&q)
                || s.artist.as_deref().unwrap_or("").to_lowercase().contains(&q)
                || s.folder_name.to_lowercase().contains(&q)
        })
        .cloned()
        .collect();
    let count_line = theme.t("{n} songs").replace("{n}", &all.len().to_string());
    let hold_hint = theme.t("Hold a song to remove it");
    let queue_list = shown.clone();

    rsx! {
        div { class: format!("flex flex-col gap-4 {}", theme.text()),
            {switcher}
            if all.is_empty() {
                Card {
                    tone: Tone::Pink,
                    icon: rsx! { Music { class: "size-5" } },
                    title: theme.t("Add your music"),
                    subtitle: theme.t("Add songs or whole folders from your phone. While a song plays, its lyrics follow along."),
                    action_label: theme.t("Add music"),
                    on_action: move |_| adding.set(true),
                }
            } else {
                div { class: "flex items-center gap-2",
                    input {
                        class: format!("flex-1 rounded-xl border px-3 py-2 text-sm bg-transparent {}", theme.line()),
                        placeholder: theme.t("Search songs, artists, folders"),
                        value: "{query}",
                        oninput: move |e| query.set(e.value()),
                    }
                    Button {
                        label: theme.t("Add"),
                        icon: rsx! { Plus { class: "size-4" } },
                        tone: Tone::Pink,
                        size: Size::Sm,
                        onclick: move |_| adding.set(true),
                    }
                }
                p { class: format!("text-xs {}", theme.muted()), "{count_line} · {hold_hint}" }
                div { class: "flex flex-col gap-1",
                    for song in shown {
                        SongRow {
                            key: "{song.id}",
                            song: song.clone(),
                            on_play: {
                                let list = queue_list.clone();
                                move |s: Song| crate::music_library::play_from(&list, s)
                            },
                            on_removed: move |_| library.set(load_library()),
                        }
                    }
                }
            }
        }
    }
}

/// Hold a song for about half a second to remove it.
const HOLD_MS: u128 = 500;

#[component]
fn SongRow(song: Song, on_play: EventHandler<Song>, on_removed: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut pressed_at = use_signal(|| None::<std::time::Instant>);
    let mut was_held = use_signal(|| false);
    let mut asking = use_signal(|| false);
    let remove_id = song.id.clone();
    let ask_title = song.title.clone();
    let by = match (&song.artist, song.duration_sec) {
        (Some(a), Some(d)) => format!("{a} · {}", clock(d)),
        (Some(a), None) => a.clone(),
        (None, Some(d)) => format!("{} · {}", song.folder_name, clock(d)),
        (None, None) => song.folder_name.clone(),
    };
    let lyrics_mark = song.has_lyrics;
    let title = song.title.clone();
    if asking() {
        let question = theme.t("Remove \"{title}\"? Its new words leave the Vault too. The file stays on your phone.").replace("{title}", &ask_title);
        return rsx! {
            div { class: format!("w-full flex flex-col gap-2 rounded-2xl px-3 py-3 border border-red-500/60 {}", theme.surface()),
                p { class: "text-sm", "{question}" }
                div { class: "flex gap-2 justify-end",
                    Button {
                        label: theme.t("Keep it"),
                        size: Size::Sm,
                        onclick: move |_| asking.set(false),
                    }
                    button {
                        class: "flex items-center gap-1 px-3 py-1.5 rounded-xl text-sm font-semibold bg-red-600 text-white",
                        onclick: move |_| {
                            crate::music_player::forget(&remove_id);
                            songs::remove(&remove_id);
                            crate::sfx::play(crate::sfx::Cue::Tap);
                            asking.set(false);
                            on_removed.call(());
                        },
                        Trash2 { class: "size-4" }
                        {theme.t("Remove")}
                    }
                }
            }
        };
    }

    let (like_id, add_id, liked) = (song.id.clone(), song.id.clone(), song.liked);
    // the song in the player glows pink, with bouncing bars
    let here = crate::music_library::now_playing(&song.id);
    let row_class = crate::music_library::row_class(&theme, here);
    rsx! {
        style { {crate::music_library::PLAYING_CSS} }
        div { class: row_class,
            if let Some(playing) = here {
                crate::music_library::PlayingBars { playing }
            }
        button {
            class: "flex-1 min-w-0 flex items-center gap-3 px-3 py-2 text-left select-none",
            // a short tap plays; holding asks to remove
            onpointerdown: move |_| {
                pressed_at.set(Some(std::time::Instant::now()));
                was_held.set(false);
            },
            onpointerup: move |_| {
                was_held.set(pressed_at().map(|t| t.elapsed().as_millis() >= HOLD_MS).unwrap_or(false));
                pressed_at.set(None);
            },
            // a scroll that started on the row isn't a hold
            onpointercancel: move |_| {
                pressed_at.set(None);
                was_held.set(false);
            },
            oncontextmenu: move |e| {
                // Android's own long-press
                e.prevent_default();
                pressed_at.set(None);
                was_held.set(false);
                crate::sfx::play(crate::sfx::Cue::Tap);
                asking.set(true);
            },
            onclick: move |_| {
                let held = was_held();
                was_held.set(false);
                if asking() {
                    // already asking
                } else if held {
                    crate::sfx::play(crate::sfx::Cue::Tap);
                    asking.set(true);
                } else {
                    on_play.call(song.clone());
                }
            },
            span { class: format!("size-10 rounded-xl flex items-center justify-center {}", theme.tone(Tone::Pink).soft),
                Music { class: "size-5" }
            }
            span { class: "flex-1 min-w-0 flex flex-col",
                span { class: "font-semibold truncate", "{title}" }
                span { class: format!("text-xs truncate {}", theme.muted()), "{by}" }
            }
            if lyrics_mark {
                FileText { class: format!("size-4 {}", theme.muted()) }
            }
        }
        crate::music_library::LikeButton { song_id: like_id, liked }
        crate::music_library::AddToPlaylist { song_id: add_id }
        }
    }
}

// ---------- adding music ----------

#[component]
fn AddMusic(on_close: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut allowed = use_signal(permissions::audio_allowed);
    let mut asked = use_signal(|| false);
    let mut folders = use_signal(|| None::<Vec<FoundFolder>>);
    let mut busy = use_signal(|| None::<String>);
    let mut note = use_signal(|| None::<String>);

    // check again every second while asking (coming back from Settings)
    use_hook(move || {
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<bool>();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if tx.unbounded_send(permissions::audio_allowed()).is_err() {
                break;
            }
        });
        spawn(async move {
            use futures_util::StreamExt;
            while let Some(now) = rx.next().await {
                if now != *allowed.peek() {
                    allowed.set(now);
                }
            }
        });
    });

    // once allowed: look for music folders
    use_effect(move || {
        if allowed() && folders.peek().is_none() && busy.peek().is_none() {
            busy.set(Some(theme.t("Looking for music on your phone…").to_string()));
            in_background(songs::scan_folders, move |found| {
                folders.set(Some(found));
                busy.set(None);
            });
        }
    });

    let mut add = move |folder: FoundFolder| {
        busy.set(Some(theme.t("Adding {f}…").replace("{f}", &folder.name())));
        let path = folder.path.clone();
        in_background(
            move || songs::add_folder(&path),
            move |n| {
                note.set(Some(theme.t("Added {n} songs.").replace("{n}", &n.to_string())));
                busy.set(None);
                folders.set(None); // scan again, to update the counts
            },
        );
    };
    let list = folders().unwrap_or_default();
    let all_folders = list.clone();
    let add_all = move |_: MouseEvent| {
        busy.set(Some(theme.t("Adding all your music…").to_string()));
        let paths: Vec<std::path::PathBuf> = all_folders.iter().map(|f| f.path.clone()).collect();
        in_background(
            move || paths.iter().map(|p| songs::add_folder(p)).sum::<u32>(),
            move |n| {
                note.set(Some(theme.t("Added {n} songs.").replace("{n}", &n.to_string())));
                busy.set(None);
                folders.set(None);
            },
        );
    };
    let ask = move |_: MouseEvent| {
        let result = if asked() { permissions::open_app_settings() } else { permissions::ask_for_audio() };
        asked.set(true);
        if result.is_err() {
            let _ = permissions::open_app_settings();
        }
    };
    let none_found = folders().is_some_and(|f| f.is_empty());

    rsx! {
        div { class: format!("flex flex-col gap-4 {}", theme.text()),
            div { class: "flex items-center gap-2",
                button { class: "p-1", onclick: move |_| on_close.call(()), ChevronLeft { class: "size-6" } }
                h2 { class: "text-xl font-bold flex-1", {theme.t("Add music")} }
            }
            if !allowed() {
                Card {
                    tone: Tone::Pink,
                    icon: rsx! { Music { class: "size-5" } },
                    title: theme.t("Let the app see your music"),
                    subtitle: if asked() { theme.t("No pop-up? Open app settings, tap Permissions, then Music and audio, and choose Allow.") } else { theme.t("The app only reads your songs. Nothing leaves your phone.") },
                    div { class: "flex flex-col gap-2 pt-3",
                        Button { label: theme.t("Allow music"), tone: Tone::Green, full_width: true, onclick: ask }
                        Button {
                            label: theme.t("Open app settings"),
                            variant: ButtonVariant::Outline,
                            tone: Tone::Blue,
                            full_width: true,
                            onclick: move |_| {
                                let _ = permissions::open_app_settings();
                            },
                        }
                    }
                }
            }
            if let Some(line) = busy() {
                p { class: format!("text-sm animate-pulse {}", theme.muted()), "{line}" }
            }
            if let Some(n) = note() {
                p { class: format!("text-sm font-semibold {}", theme.tone(Tone::Green).fg), "{n}" }
            }
            if none_found {
                Card {
                    title: theme.t("No music found"),
                    subtitle: theme.t("Put songs in your phone's Music or Download folder, then come back."),
                }
            }
            if list.len() > 1 && busy().is_none() {
                Button {
                    label: theme.t("Add all"),
                    icon: rsx! { FolderPlus { class: "size-4" } },
                    tone: Tone::Pink,
                    full_width: true,
                    onclick: add_all,
                }
            }
            for folder in list {
                FolderRow {
                    key: "{folder.path.display()}",
                    folder: folder.clone(),
                    disabled: busy().is_some(),
                    on_add: move |f: FoundFolder| add(f),
                }
            }
        }
    }
}

#[component]
fn FolderRow(folder: FoundFolder, disabled: bool, on_add: EventHandler<FoundFolder>) -> Element {
    let theme = use_theme();
    let name = folder.name();
    let where_line = folder.path.display().to_string();
    let count = if folder.added >= folder.songs {
        theme.t("{n} songs · all added").replace("{n}", &folder.songs.to_string())
    } else if folder.added > 0 {
        theme.t("{n} songs · {a} added").replace("{n}", &folder.songs.to_string()).replace("{a}", &folder.added.to_string())
    } else {
        theme.t("{n} songs").replace("{n}", &folder.songs.to_string())
    };
    let done = folder.added >= folder.songs;
    rsx! {
        div { class: format!("flex items-center gap-3 rounded-2xl px-3 py-2 {}", theme.surface()),
            span { class: "flex-1 min-w-0 flex flex-col",
                span { class: "font-semibold truncate", "{name}" }
                span { class: format!("text-xs truncate {}", theme.muted()), "{count}" }
                span { class: format!("text-[10px] truncate {}", theme.muted()), "{where_line}" }
            }
            if !done {
                Button {
                    label: theme.t("Add"),
                    tone: Tone::Pink,
                    size: Size::Sm,
                    disabled,
                    onclick: move |_| on_add.call(folder.clone()),
                }
            }
        }
    }
}

// ---------- the player ----------

/// Where the lyrics stand.
#[derive(Clone, PartialEq)]
enum LyricsState {
    Looking,
    Found(Lyrics),
    None,
}

fn js(code: String) {
    let _ = document::eval(&code);
}

/// The full-screen player, over any screen (opened from music_player's bar).
#[component]
pub fn SongPlayer(song: Song) -> Element {
    use crate::music_player as player;
    let theme = use_theme();
    let state = player::STATE();
    let now = state.position;
    let length = if state.length > 0.0 { state.length } else { song.duration_sec.unwrap_or(0.0) };
    let paused = !state.playing;
    let has_next = player::has_next();
    let mut lyrics = use_signal(|| LyricsState::Looking);
    // timing plain lyrics by tapping: the next line to time
    let mut syncing = use_signal(|| None::<usize>);
    let mut pasting = use_signal(|| false);
    let mut paste_text = use_signal(String::new);
    let mut confirm_remove = use_signal(|| false);
    // the song's words reach the Vault only if you ask
    let count_id = song.id.clone();
    let mut new_count = use_signal(|| 0u32);
    let mut learn_note = use_signal(|| None::<String>);
    // a few emoji under each line: the idea, without English
    let mut hints = use_signal(Vec::<String>::new);
    let mut hints_on = use_signal(|| true);
    use_effect(move || {
        if let LyricsState::Found(l) = &*lyrics.read() {
            new_count.set(songs::new_word_count(&count_id));
            let texts: Vec<String> = l.lines.iter().map(|x| x.text.clone()).collect();
            hints.set(songs::line_pictures(&texts));
        }
    });

    // the lyrics: saved ones, else the song's files or LRCLIB
    // (MusicDock keys this player by song, so a new song looks again)
    let lyrics_for = song.clone();
    use_hook(move || {
        match songs::load_lyrics(&lyrics_for.id) {
            Some(l) => lyrics.set(LyricsState::Found(l)),
            None => {
                let s = lyrics_for.clone();
                in_background(
                    move || songs::find_lyrics(&s),
                    move |found: Option<Lyrics>| lyrics.set(found.map(LyricsState::Found).unwrap_or(LyricsState::None)),
                );
            }
        }
    });

    let ms = (now * 1000.0) as u32;
    let current_lyrics = match lyrics() {
        LyricsState::Found(l) => Some(l),
        _ => None,
    };
    let active = current_lyrics.as_ref().and_then(|l| if l.synced() { l.line_at(ms) } else { None });

    // keep the line being sung in the middle
    use_effect(move || {
        let ms = (player::STATE().position * 1000.0) as u32;
        let active_now = match &*lyrics.read() {
            LyricsState::Found(l) if l.synced() => l.line_at(ms),
            _ => None,
        };
        if let Some(i) = active_now {
            js(format!("document.getElementById('lyric-{i}')?.scrollIntoView({{ behavior: 'smooth', block: 'center' }})"));
        }
    });

    let title = song.title.clone();
    let artist = song.artist.clone().unwrap_or_else(|| song.folder_name.clone());
    let progress = if length > 0.0 { (now / length * 1000.0) as i64 } else { 0 };
    let time_line = format!("{} / {}", clock(now), clock(length));
    let play_icon = if paused { rsx! { Play { class: "size-7" } } } else { rsx! { Pause { class: "size-7" } } };
    // back: the music keeps playing, in the small bar
    let close = move |_: MouseEvent| player::hide();
    let remove_id = song.id.clone();

    // lines to show, with their classes
    let hint_list = hints();
    let show_hints = hints_on();
    let lines: Vec<(usize, String, String, Option<u32>, String, String)> = current_lyrics
        .as_ref()
        .map(|l| {
            l.lines
                .iter()
                .enumerate()
                .map(|(i, line): (usize, &Line)| {
                    let class = match active {
                        Some(a) if a == i => format!("text-2xl font-extrabold transition-all {}", theme.text()),
                        Some(a) if i < a => format!("text-lg font-semibold opacity-40 transition-all {}", theme.text()),
                        _ => format!("text-lg font-semibold opacity-60 transition-all {}", theme.text()),
                    };
                    let text = if line.text.is_empty() { "♪".to_string() } else { line.text.clone() };
                    let hint = if show_hints { hint_list.get(i).cloned().unwrap_or_default() } else { String::new() };
                    let hint_class = match active {
                        Some(a) if a == i => "text-2xl tracking-widest transition-all",
                        _ => "text-base tracking-widest opacity-60 transition-all",
                    }
                    .to_string();
                    (i, text, class, line.ms, hint, hint_class)
                })
                .collect()
        })
        .unwrap_or_default();
    let is_plain = current_lyrics.as_ref().is_some_and(|l| !l.synced());
    let source_line = current_lyrics.as_ref().map(|l| match l.source.as_str() {
        "lrclib" => theme.t("Lyrics: LRCLIB").to_string(),
        "file" | "tags" => theme.t("Lyrics: from the song file").to_string(),
        "tapped" => theme.t("Lyrics: timed by you").to_string(),
        _ => theme.t("Lyrics: added by you").to_string(),
    });

    // tap-to-time: give the next line the current time
    let sync_id = song.id.clone();
    let tap = move |_: MouseEvent| {
        let Some(next) = syncing() else { return };
        let LyricsState::Found(mut l) = lyrics() else { return };
        if let Some(line) = l.lines.get_mut(next) {
            line.ms = Some((player::STATE.peek().position * 1000.0) as u32);
        }
        if next + 1 >= l.lines.len() {
            l.source = "tapped".into();
            let _ = songs::save_lyrics(&sync_id, &l);
            syncing.set(None);
        } else {
            syncing.set(Some(next + 1));
        }
        lyrics.set(LyricsState::Found(l));
    };
    let whisper_id = song.id.clone();
    let learn_id = song.id.clone();
    let hints_label = if hints_on() { theme.t("Emoji hints: on") } else { theme.t("Emoji hints: off") };
    let learn_label = theme.t("Learn this song's new words ({n})").replace("{n}", &new_count().min(15).to_string());
    let paste_id = song.id.clone();
    let save_paste = move |_: MouseEvent| {
        let l = songs::pasted_lyrics(&paste_text());
        if !l.lines.is_empty() {
            let _ = songs::save_lyrics(&paste_id, &l);
            lyrics.set(LyricsState::Found(l));
        }
        pasting.set(false);
    };
    let retry_song = song.clone();
    let retry = move |_: MouseEvent| {
        lyrics.set(LyricsState::Looking);
        let s = retry_song.clone();
        in_background(
            move || songs::find_lyrics(&s),
            move |found: Option<Lyrics>| lyrics.set(found.map(LyricsState::Found).unwrap_or(LyricsState::None)),
        );
    };
    let sync_label = match syncing() {
        Some(i) => theme.t("Tap as line {n} starts").replace("{n}", &(i + 1).to_string()),
        None => String::new(),
    };

    let like_id = song.id.clone();
    let liked_now = crate::store::read(|c| Ok(crate::music_library::liked_ids(c).contains(&song.id))).unwrap_or(false);
    rsx! {
        div { class: format!("fixed inset-0 z-50 flex flex-col {} {}", theme.bg(), theme.text()),
            // top: back, title, heart, add to playlist, remove
            div { class: "flex items-center gap-2 px-4 pt-4",
                button { class: "p-1", onclick: close, ChevronLeft { class: "size-6" } }
                div { class: "flex-1 min-w-0 flex flex-col",
                    span { class: "font-bold truncate", "{title}" }
                    span { class: format!("text-xs truncate {}", theme.muted()), "{artist}" }
                }
                crate::music_library::LikeButton { song_id: like_id.clone(), liked: liked_now }
                crate::music_library::AddToPlaylist { song_id: like_id.clone() }
                button {
                    class: if confirm_remove() { "px-2 py-1 rounded-lg text-xs bg-red-600 text-white" } else { "p-1 opacity-60" },
                    onclick: move |_| {
                        if confirm_remove() {
                            player::forget(&remove_id);
                            songs::remove(&remove_id);
                        } else {
                            confirm_remove.set(true);
                        }
                    },
                    if confirm_remove() { {theme.t("Remove?")} } else { Trash2 { class: "size-5" } }
                }
            }

            // lyrics
            div { class: "flex-1 overflow-y-auto px-6 py-10 flex flex-col gap-5 text-center",
                match lyrics() {
                    LyricsState::Looking => rsx! {
                        p { class: format!("animate-pulse {}", theme.muted()), {theme.t("Looking for lyrics…")} }
                    },
                    LyricsState::None if !pasting() => rsx! {
                        div { class: "flex flex-col items-center gap-3 pt-10",
                            Music { class: format!("size-10 {}", theme.muted()) }
                            p { class: theme.muted(), {theme.t("No lyrics found for this song.")} }
                            Button {
                                label: theme.t("Paste lyrics"),
                                icon: rsx! { FileText { class: "size-4" } },
                                tone: Tone::Pink,
                                onclick: move |_| pasting.set(true),
                            }
                            Button {
                                label: theme.t("Look again"),
                                variant: ButtonVariant::Outline,
                                tone: Tone::Blue,
                                onclick: retry,
                            }
                            div { class: "w-full pt-4",
                                crate::transcribe::ListenForWords {
                                    target: crate::transcribe::Target::Song,
                                    id: song.id.clone(),
                                    path: song.path.clone(),
                                    on_done: move |_| {
                                        if let Some(l) = songs::load_lyrics(&whisper_id) {
                                            lyrics.set(LyricsState::Found(l));
                                        }
                                    },
                                }
                            }
                        }
                    },
                    _ => rsx! {
                        for (i , text , class , at , hint , hint_class) in lines {
                            div {
                                key: "{i}",
                                id: "lyric-{i}",
                                class: "cursor-pointer flex flex-col items-center gap-1",
                                onclick: move |_| {
                                    if let Some(t) = at {
                                        player::seek(t as f64 / 1000.0);
                                    }
                                },
                                p { class: class, "{text}" }
                                if !hint.is_empty() {
                                    p { class: hint_class, "{hint}" }
                                }
                            }
                        }
                    },
                }
                if matches!(lyrics(), LyricsState::Found(_)) && hint_list.iter().any(|h| !h.is_empty()) {
                    div { class: "pt-2",
                        Button {
                            label: hints_label,
                            variant: ButtonVariant::Ghost,
                            size: Size::Sm,
                            onclick: move |_| hints_on.set(!hints_on()),
                        }
                    }
                }
                if let Some(n) = learn_note() {
                    p { class: format!("text-sm font-semibold {}", theme.tone(Tone::Green).fg), "{n}" }
                } else if new_count() > 0 && matches!(lyrics(), LyricsState::Found(_)) {
                    div { class: "pt-2",
                        Button {
                            label: learn_label,
                            variant: ButtonVariant::Outline,
                            tone: Tone::Purple,
                            onclick: move |_| {
                                let n = songs::add_new_words(&learn_id);
                                learn_note.set(Some(theme.t("{n} new words are up next in your Vault.").replace("{n}", &n.to_string())));
                                new_count.set(0);
                                crate::sfx::play(crate::sfx::Cue::Coins);
                            },
                        }
                    }
                }
                if pasting() {
                    div { class: "flex flex-col gap-2 text-left",
                        p { class: format!("text-xs {}", theme.muted()), {theme.t("Paste the lyrics, one line per line. Timed [00:12.34] lyrics work too.")} }
                        textarea {
                            class: format!("w-full h-64 rounded-xl border p-3 text-sm bg-transparent {}", theme.line()),
                            value: "{paste_text}",
                            oninput: move |e| paste_text.set(e.value()),
                        }
                        div { class: "flex gap-2",
                            Button { label: theme.t("Save"), tone: Tone::Green, onclick: save_paste }
                            Button { label: theme.t("Cancel"), variant: ButtonVariant::Outline, tone: Tone::Neutral, onclick: move |_| pasting.set(false) }
                        }
                    }
                }
            }

            // bottom: lyrics tools, progress, controls
            div { class: "px-5 pb-8 pt-3 flex flex-col gap-3",
                if let Some(s) = source_line {
                    p { class: format!("text-[10px] text-center {}", theme.muted()), "{s}" }
                }
                if is_plain && syncing().is_none() {
                    Button {
                        label: theme.t("Time these lyrics by tapping"),
                        variant: ButtonVariant::Outline,
                        tone: Tone::Pink,
                        size: Size::Sm,
                        full_width: true,
                        onclick: move |_| {
                            syncing.set(Some(0));
                            player::seek(0.0);
                        },
                    }
                }
                if syncing().is_some() {
                    button {
                        class: format!("w-full py-6 rounded-2xl text-lg font-bold {} {}", theme.tone(Tone::Pink).soft, theme.tone(Tone::Pink).border),
                        onclick: tap,
                        "{sync_label}"
                    }
                }
                input {
                    r#type: "range",
                    min: "0",
                    max: "1000",
                    value: "{progress}",
                    class: "w-full accent-pink-500",
                    oninput: move |e| {
                        if let Ok(v) = e.value().parse::<f64>() {
                            player::seek(v / 1000.0 * length);
                        }
                    },
                }
                p { class: format!("text-xs text-center {}", theme.muted()), "{time_line}" }
                div { class: "flex items-center justify-center gap-5",
                    button {
                        class: "p-2",
                        onclick: move |_| player::previous(),
                        ChevronLeft { class: "size-7" }
                    }
                    button {
                        class: "p-2",
                        onclick: move |_| player::skip(-5.0),
                        RotateCcw { class: "size-6" }
                    }
                    button {
                        class: format!("size-16 rounded-full flex items-center justify-center {}", theme.tone(Tone::Pink).fill),
                        onclick: move |_| player::toggle(),
                        {play_icon}
                    }
                    button {
                        class: "p-2",
                        onclick: move |_| player::skip(10.0),
                        RotateCw { class: "size-6" }
                    }
                    button {
                        class: if has_next { "p-2" } else { "p-2 opacity-30" },
                        disabled: !has_next,
                        onclick: move |_| {
                            player::next();
                        },
                        ChevronRight { class: "size-7" }
                    }
                }
            }
        }
    }
}
