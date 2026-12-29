//! Media → Video: your own video files and pasted links, a player, and each
//! episode's words.
//!
//! * Add files: whole folders from the phone (episodes, films, clips). They
//!   play here, with their Italian subtitles under the picture if there's an
//!   .srt/.vtt next to the file.
//! * Add a link: YouTube links play in the embedded YouTube player; other
//!   links open in the browser. Any link can open in Stream (the app's own
//!   browser), which listens along.
//! * Stream (stream.rs): a real browser inside the app, with the words
//!   written down as they're heard.
//! * Listening along: while your own file plays, the subtitle lines that go by
//!   are saved as words you heard (exposure, never practice).
//! * No subtitles? Whisper can listen to your file and write them
//!   (transcribe.rs); or paste them.
//! * Episode words: how much of the episode you understood, the words that
//!   are new to you (one tap puts them in the Vault), and your score each time
//!   you watch it. Paste subtitles or a transcript to get this for any video,
//!   links included.

use dioxus::prelude::*;
use icons::{ChevronLeft, ExternalLink, FileText, Film, FolderPlus, Link, Pencil, Plus, Trash2, TvMinimalPlay};

use super::VideoItem;
use crate::app_data::use_app_data;
use crate::components::*;
use crate::library;
use crate::permissions;
use crate::songs::FoundFolder;
use crate::store;
use crate::videos::{self, EpisodeReport, Heard};

// Stream lives in pages/media/stream.rs, beside this file.
#[path = "stream.rs"]
mod stream_page;
pub use stream_page::{StreamPage, STREAM_OPEN};

/// Put a number into a translated line such as "Your videos · {n}".
fn fill(template: &str, n: u32) -> String {
    template.replace("{n}", &n.to_string())
}

fn thumbnail(video: &VideoItem) -> Option<String> {
    library::youtube_id(&video.location).map(|id| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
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

#[derive(Clone, Copy, PartialEq)]
enum Adding {
    No,
    Link,
    Files,
}

#[component]
pub fn VideoPage() -> Element {
    let theme = use_theme();
    let data = use_app_data();
    let mut watching = use_signal(|| None::<String>);
    let mut adding = use_signal(|| Adding::No);
    let mut link = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut notice = use_signal(|| None::<String>);
    // picking several videos to delete at once
    let mut selecting = use_signal(|| false);
    let mut picked = use_signal(std::collections::BTreeSet::<String>::new);
    let mut confirm_many = use_signal(|| false);

    // Stream: the real browser, listening along (stream.rs)
    if let Some(start) = STREAM_OPEN() {
        return rsx! {
            StreamPage {
                start,
                on_close: move |_| *STREAM_OPEN.write() = None,
            }
        };
    }

    if let Some(video_id) = watching() {
        return rsx! {
            VideoPlayer {
                video_id,
                on_close: move |_| {
                    watching.set(None);
                    data.refresh_after_media();
                },
            }
        };
    }

    if adding() == Adding::Files {
        return rsx! {
            AddVideos {
                on_close: move |_| {
                    adding.set(Adding::No);
                    data.refresh_after_media();
                },
            }
        };
    }

    let videos = data.videos.read().clone();
    let all_ids: Vec<String> = videos.iter().map(|v| v.id.clone()).collect();
    let scores = store::read(videos::latest_scores).unwrap_or_default();
    let owned_ids: std::collections::HashSet<String> = store::write(|tx| {
        crate::shop::ensure(tx)?;
        let mut q = tx.prepare("SELECT video_id FROM video_owned")?;
        let ids = q.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    })
    .unwrap_or_default();
    let count = videos.len() as u32;

    let mut save = move || {
        let url = link();
        let title = name();
        let title = title.trim();
        let title = if title.is_empty() { None } else { Some(title) };
        match store::write(|tx| library::add_video_link(tx, &url, title)) {
            Some(Some(_)) => {
                link.set(String::new());
                name.set(String::new());
                adding.set(Adding::No);
                notice.set(Some(theme.t("Video added").to_string()));
                data.refresh_after_media();
            }
            Some(None) => notice.set(Some(theme.t("That doesn't look like a link.").to_string())),
            None => notice.set(Some(theme.t("Could not save the video.").to_string())),
        }
    };

    let input_class = format!(
        "w-full h-12 rounded-2xl border px-4 text-sm outline-none {} {} {}",
        theme.deep(),
        theme.line(),
        theme.text()
    );
    let select_label = if selecting() { theme.t("Done") } else { theme.t("Select") };
    let picked_line = theme.t("{n} selected").replace("{n}", &picked.read().len().to_string());
    let delete_many_label = if confirm_many() {
        theme.t("Tap again to remove {n}").replace("{n}", &picked.read().len().to_string())
    } else {
        theme.t("Remove").to_string()
    };
    let link_label = if adding() == Adding::Link { theme.t("Cancel") } else { theme.t("Add link") };

    rsx! {
        div { class: "flex flex-col gap-4",
            div { class: "flex items-center justify-between gap-2",
                h2 { class: "font-bold flex-1", {fill(theme.t("Your videos · {n}"), count)} }
                Button {
                    label: theme.t("Add files"),
                    icon: rsx! { FolderPlus { class: "size-4" } },
                    tone: Tone::Purple,
                    size: Size::Sm,
                    onclick: move |_| adding.set(Adding::Files),
                }
                Button {
                    label: theme.t("Stream"),
                    icon: rsx! { TvMinimalPlay { class: "size-4" } },
                    tone: Tone::Blue,
                    size: Size::Sm,
                    onclick: move |_| *STREAM_OPEN.write() = Some(String::new()),
                }
                Button {
                    label: link_label,
                    icon: rsx! { Plus { class: "size-4" } },
                    variant: ButtonVariant::Outline,
                    size: Size::Sm,
                    onclick: move |_| adding.set(if adding() == Adding::Link { Adding::No } else { Adding::Link }),
                }
                if count > 0 {
                    Button {
                        label: select_label,
                        variant: ButtonVariant::Ghost,
                        size: Size::Sm,
                        onclick: move |_| {
                            selecting.set(!selecting());
                            picked.write().clear();
                            confirm_many.set(false);
                        },
                    }
                }
            }
            if selecting() {
                div { class: format!("flex items-center gap-2 rounded-2xl px-3 py-2 {}", theme.surface()),
                    span { class: "text-sm font-semibold flex-1", "{picked_line}" }
                    button {
                        class: format!("text-xs underline {}", theme.muted()),
                        onclick: move |_| {
                            let all: std::collections::BTreeSet<String> = all_ids.iter().cloned().collect();
                            let everything = picked.read().len() == all.len();
                            picked.set(if everything { Default::default() } else { all });
                            confirm_many.set(false);
                        },
                        {theme.t("All / none")}
                    }
                    Button {
                        label: delete_many_label,
                        icon: rsx! { Trash2 { class: "size-4" } },
                        tone: Tone::Coral,
                        size: Size::Sm,
                        disabled: picked.read().is_empty(),
                        onclick: move |_| {
                            if !confirm_many() {
                                confirm_many.set(true);
                            } else {
                                let ids: Vec<String> = picked.read().iter().cloned().collect();
                                // the files stay on the phone; the app forgets them, their words and scores
                                store::write(|tx| {
                                    crate::shop::ensure(tx)?;
                                    for id in &ids {
                                        videos::forget(tx, id)?;
                                        tx.execute("DELETE FROM video_unlocks WHERE video_id = ?1", rusqlite::params![id])?;
                                        tx.execute("DELETE FROM video_owned WHERE video_id = ?1", rusqlite::params![id])?;
                                        library::delete_video(tx, id)?;
                                    }
                                    Ok(())
                                });
                                notice.set(Some(theme.t("Removed {n} videos. The files are still on your phone.").replace("{n}", &ids.len().to_string())));
                                picked.write().clear();
                                confirm_many.set(false);
                                selecting.set(false);
                                data.refresh_after_media();
                            }
                        },
                    }
                }
            }

            if adding() == Adding::Link {
                Card {
                    icon: rsx! { Link { class: "size-5" } },
                    title: theme.t("Paste a link"),
                    subtitle: theme.t("YouTube links play here. Other links open in your browser."),
                    div { class: "flex flex-col gap-2 mt-3",
                        input {
                            class: input_class.clone(),
                            r#type: "url",
                            placeholder: "https://youtube.com/watch?v=…",
                            value: link(),
                            oninput: move |e| link.set(e.value()),
                        }
                        input {
                            class: input_class,
                            r#type: "text",
                            placeholder: theme.t("Title (optional)"),
                            value: name(),
                            oninput: move |e| name.set(e.value()),
                        }
                        Button {
                            label: theme.t("Add"),
                            full_width: true,
                            disabled: link().trim().is_empty(),
                            onclick: move |_| save(),
                        }
                    }
                }
            }

            if let Some(line) = notice() {
                Card {
                    tone: Tone::Green,
                    variant: CardVariant::Tinted,
                    size: Size::Sm,
                    title: line,
                    on_dismiss: move |_| notice.set(None),
                }
            }

            if videos.is_empty() && adding() == Adding::No {
                Card {
                    icon: rsx! { Film { class: "size-5" } },
                    title: theme.t("No videos yet"),
                    subtitle: theme.t("Add Italian episodes or films from your phone, or paste a link. With Italian subtitles, the app follows the words with you."),
                }
            }

            div { class: "grid grid-cols-2 gap-3",
                for video in videos {
                    if selecting() {
                        div {
                            key: "sel-{video.id}",
                            class: if picked.read().contains(&video.id) { "relative rounded-2xl ring-4 ring-pink-500" } else { "relative rounded-2xl opacity-70" },
                            onclick: {
                                let id = video.id.clone();
                                move |_| {
                                    let mut set = picked.write();
                                    if !set.remove(&id) {
                                        set.insert(id.clone());
                                    }
                                    confirm_many.set(false);
                                }
                            },
                            // a layer over the tile, so a tap selects instead of opening
                            div { class: "absolute inset-0 z-10 flex items-start justify-end p-2",
                                span {
                                    class: if picked.read().contains(&video.id) { "size-7 rounded-full bg-pink-500 text-white flex items-center justify-center font-bold" } else { "size-7 rounded-full border-2 border-white/80 bg-black/40" },
                                    if picked.read().contains(&video.id) { "✓" }
                                }
                            }
                            VideoTile {
                                score: scores.get(&video.id).copied(),
                                owned: owned_ids.contains(&video.id),
                                video: video.clone(),
                                on_open: move |_: String| {},
                            }
                        }
                    } else {
                        VideoTile {
                            key: "{video.id}",
                            score: scores.get(&video.id).copied(),
                            owned: owned_ids.contains(&video.id),
                            video,
                            on_open: move |id: String| watching.set(Some(id)),
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn VideoTile(video: VideoItem, score: Option<u32>, owned: bool, on_open: EventHandler<String>) -> Element {
    let theme = use_theme();
    let place = if video.origin == "imported" { theme.t("On your phone").to_string() } else { video.site.clone().unwrap_or_default() };
    let place = if owned { format!("{place} · {}", theme.t("Yours")) } else { place };
    let meta = match score {
        Some(s) => format!("{place} · {s}%"),
        None => place,
    };
    let id = video.id.clone();

    match (thumbnail(&video), video.progress) {
        (Some(image), Some(progress)) => rsx! {
            MediaCard { image, title: video.title.clone(), meta, progress, onclick: move |_| on_open.call(id.clone()) }
        },
        (Some(image), None) => rsx! {
            MediaCard { image, title: video.title.clone(), meta, onclick: move |_| on_open.call(id.clone()) }
        },
        (None, Some(progress)) => rsx! {
            MediaCard { tone: Tone::Purple, title: video.title.clone(), meta, progress, onclick: move |_| on_open.call(id.clone()) }
        },
        (None, None) => rsx! {
            MediaCard { tone: Tone::Purple, title: video.title.clone(), meta, onclick: move |_| on_open.call(id.clone()) }
        },
    }
}

// ─── Adding files ──────────────────────────────────────────────────────────

#[component]
fn AddVideos(on_close: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut allowed = use_signal(permissions::video_allowed);
    let mut asked = use_signal(|| false);
    let mut folders = use_signal(|| None::<Vec<FoundFolder>>);
    let mut busy = use_signal(|| None::<String>);
    let mut note = use_signal(|| None::<String>);

    // check again every second while asking (coming back from Settings)
    use_hook(move || {
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<bool>();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if tx.unbounded_send(permissions::video_allowed()).is_err() {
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

    // once allowed: look for video folders
    use_effect(move || {
        if allowed() && folders.peek().is_none() && busy.peek().is_none() {
            busy.set(Some(theme.t("Looking for videos on your phone…").to_string()));
            in_background(videos::scan_folders, move |found| {
                folders.set(Some(found));
                busy.set(None);
            });
        }
    });

    let mut add = move |folder: FoundFolder| {
        busy.set(Some(theme.t("Adding {f}…").replace("{f}", &folder.name())));
        let path = folder.path.clone();
        in_background(
            move || videos::add_folder(&path),
            move |n| {
                note.set(Some(theme.t("Added {n} videos.").replace("{n}", &n.to_string())));
                busy.set(None);
                folders.set(None); // scan again, to update the counts
            },
        );
    };
    let ask = move |_: MouseEvent| {
        let result = if asked() { permissions::open_app_settings() } else { permissions::ask_for_video() };
        asked.set(true);
        if result.is_err() {
            let _ = permissions::open_app_settings();
        }
    };
    let list = folders().unwrap_or_default();
    let none_found = folders().is_some_and(|f| f.is_empty());
    let allow_hint = if asked() {
        theme.t("No pop-up? Open app settings, tap Permissions, then Photos and videos, and choose Allow.")
    } else {
        theme.t("The app only reads your videos. Nothing leaves your phone.")
    };

    rsx! {
        div { class: format!("flex flex-col gap-4 {}", theme.text()),
            div { class: "flex items-center gap-2",
                button { class: "p-1", onclick: move |_| on_close.call(()), ChevronLeft { class: "size-6" } }
                h2 { class: "text-xl font-bold flex-1", {theme.t("Add videos")} }
            }
            if !allowed() {
                Card {
                    tone: Tone::Purple,
                    icon: rsx! { Film { class: "size-5" } },
                    title: theme.t("Let the app see your videos"),
                    subtitle: allow_hint,
                    div { class: "flex flex-col gap-2 pt-3",
                        Button { label: theme.t("Allow videos"), tone: Tone::Green, full_width: true, onclick: ask }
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
            p { class: format!("text-xs {}", theme.muted()),
                {theme.t("Tip: put the Italian subtitles next to each video with the same name (Episodio 1.mp4 and Episodio 1.srt), and the app follows the words with you.")}
            }
            if let Some(line) = busy() {
                p { class: format!("text-sm animate-pulse {}", theme.muted()), "{line}" }
            }
            if let Some(n) = note() {
                p { class: format!("text-sm font-semibold {}", theme.tone(Tone::Green).fg), "{n}" }
            }
            if none_found {
                Card {
                    title: theme.t("No videos found"),
                    subtitle: theme.t("Put videos in your phone's Movies or Download folder, then come back."),
                }
            }
            for folder in list {
                VideoFolderRow {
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
fn VideoFolderRow(folder: FoundFolder, disabled: bool, on_add: EventHandler<FoundFolder>) -> Element {
    let theme = use_theme();
    let name = folder.name();
    let where_line = folder.path.display().to_string();
    let count = if folder.added >= folder.songs {
        theme.t("{n} videos · all added").replace("{n}", &folder.songs.to_string())
    } else if folder.added > 0 {
        theme.t("{n} videos · {a} added").replace("{n}", &folder.songs.to_string()).replace("{a}", &folder.added.to_string())
    } else {
        theme.t("{n} videos").replace("{n}", &folder.songs.to_string())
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
                    tone: Tone::Purple,
                    size: Size::Sm,
                    disabled,
                    onclick: move |_| on_add.call(folder.clone()),
                }
            }
        }
    }
}

// ─── Player ────────────────────────────────────────────────────────────────

/// Reports [time, length, paused] from the page's <video> every 300 ms.
const POLL_JS: &str = r#"
setInterval(() => {
  const v = document.getElementById('ep-video');
  if (v) dioxus.send([v.currentTime || 0, v.duration || 0, v.paused ? 1 : 0]);
}, 300);
await new Promise(() => {});
"#;

/// How much of the screen Android's video player takes.
const NATIVE_PERCENT: i32 = 36;

/// Pause your file, in whichever player it's playing.
fn pause_video(native: bool) {
    if native {
        crate::android_bridge::video_pause();
    } else {
        let _ = document::eval("document.getElementById('ep-video')?.pause()");
    }
}

fn play_video(native: bool) {
    if native {
        crate::android_bridge::video_play();
    } else {
        let _ = document::eval("document.getElementById('ep-video')?.play()");
    }
}

fn saved_position(id: &str) -> f64 {
    store::read(|c| c.query_row("SELECT position_sec FROM videos WHERE id = ?1", rusqlite::params![id], |r| r.get(0))).unwrap_or(0.0)
}

/// Full screen: your file (with subtitles and listening along), the embedded
/// player (YouTube) or an Open button (other sites); then the episode's
/// words, pasting subtitles, rename and delete.
#[component]
fn VideoPlayer(video_id: String, on_close: EventHandler<()>) -> Element {
    let theme = use_theme();
    let data = use_app_data();
    let id = video_id.clone();
    use_hook(move || store::write(|tx| library::touch_video(tx, &id)));
    videos::use_video_server();
    let mut renaming = use_signal(|| false);
    let mut new_title = use_signal(String::new);
    let mut confirm_delete = use_signal(|| false);
    let cue_id = video_id.clone();
    let mut cues = use_signal(move || videos::load_cues(&cue_id));
    let report_id = video_id.clone();
    let mut report = use_signal(move || store::read(|c| videos::report(c, &report_id)).unwrap_or_default());
    let mut subs_on = use_signal(|| true);
    let mut now_ms = use_signal(|| 0u32);
    let mut heard = use_signal(Heard::default);
    let mut pending = use_signal(String::new);
    let mut pasting = use_signal(|| false);
    let mut paste_text = use_signal(String::new);
    let mut note = use_signal(|| None::<String>);
    // watch time (shop.rs): which minutes are yours; the lock panel when you reach one that isn't
    let watch_id = video_id.clone();
    let mut watch = use_signal(move || crate::shop::watch_state(&watch_id));
    let mut gate = use_signal(|| None::<(u32, u32)>);
    // Android's own player (MKV, surround sound): playing in it, and what went wrong
    let mut native = use_signal(|| false);
    let mut native_problem = use_signal(|| None::<String>);
    use_drop(crate::android_bridge::video_close);

    let Some(video) = data.videos.read().iter().find(|v| v.id == video_id).cloned() else {
        return rsx! {};
    };
    let is_file = video.origin == "imported";

    // your own file: resume, then follow along. Android's own player first
    // (MKV and surround sound work there); the page's player if it's missing.
    let follow_id = video_id.clone();
    let follow_path = video.location.clone();
    use_hook(move || {
        if !is_file {
            return;
        }
        let resume = saved_position(&follow_id);
        let id = follow_id.clone();
        let opened = crate::android_bridge::video_open(&follow_path, NATIVE_PERCENT, (resume * 1000.0) as i32);
        if opened.is_ok() {
            native.set(true);
        } else {
            let _ = document::eval(&format!(
                "const v = document.getElementById('ep-video'); if (v) {{ v.addEventListener('loadedmetadata', () => {{ v.currentTime = {resume}; }}, {{ once: true }}); }}"
            ));
        }
        let use_native = opened.is_ok();
        spawn(async move {
            let mut ticks = 0u32;
            let mut shown_line = String::new();
            // one look at where the video is: (seconds in, length in seconds)
            let mut on_tick = move |at: f64, length: f64| {
                let ms = (at * 1000.0) as u32;
                now_ms.set(ms);
                // reached a minute that isn't unlocked: spare minutes if allowed, else the lock panel
                let total = (length / 60.0).ceil() as u32;
                let minute = (at / 60.0) as u32;
                let locked = {
                    let w = watch.peek();
                    total > 0 && !w.owned && minute < total && !w.unlocked.contains(&minute)
                };
                if locked && gate.peek().is_none() {
                    let use_bag = crate::shop::spare_minutes_auto() && watch.peek().bag > 0;
                    let auto = use_bag && crate::shop::unlock(&id, minute, total, 10, crate::shop::PayWith::Bag).is_ok();
                    watch.set(crate::shop::watch_state(&id));
                    if !auto || !watch.peek().unlocked.contains(&minute) {
                        pause_video(use_native);
                        if use_native {
                            crate::android_bridge::video_leave_full();
                        }
                        gate.set(Some((minute, total)));
                    }
                }
                // subtitles on the picture (Android's player)
                if use_native {
                    let line = if *subs_on.peek() {
                        let c = cues.peek();
                        videos::cue_at(&c, ms).map(|i| c[i].text.clone()).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    if line != shown_line {
                        crate::android_bridge::video_subtitle(&line);
                        shown_line = line;
                    }
                }
                // the lines that just went by: words you heard
                let new_text = heard.write().take_new(&cues.peek(), ms);
                if !new_text.is_empty() {
                    let mut p = pending.write();
                    p.push('\n');
                    p.push_str(&new_text);
                }
                ticks += 1;
                // about every 10 seconds: save them, and where you are
                if ticks % 33 == 0 {
                    let text = std::mem::take(&mut *pending.write());
                    videos::record_heard(&id, &text);
                    let finished = length > 0.0 && at >= length - 5.0;
                    store::write(|tx| library::save_video_position(tx, &id, at, finished));
                    if !text.is_empty() {
                        report.set(store::read(|c| videos::report(c, &id)).unwrap_or_default());
                    }
                }
            };

            if use_native {
                let (tx, mut rx) = futures_channel::mpsc::unbounded::<()>();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    if tx.unbounded_send(()).is_err() {
                        break;
                    }
                });
                use futures_util::StreamExt;
                while rx.next().await.is_some() {
                    while let Some(ev) = crate::android_bridge::video_event() {
                        if let Some(code) = ev.strip_prefix("error:") {
                            native_problem.set(Some(code.to_string()));
                        }
                    }
                    if let Some((pos, len, _playing)) = crate::android_bridge::video_state() {
                        on_tick(pos as f64 / 1000.0, len as f64 / 1000.0);
                    }
                }
            } else {
                let mut poll = document::eval(POLL_JS);
                while let Ok(v) = poll.recv::<Vec<f64>>().await {
                    if v.len() == 3 {
                        on_tick(v[0], v[1]);
                    }
                }
            }
        });
    });

    let embed = library::youtube_id(&video.location).map(|yt| {
        format!("https://www.youtube.com/embed/{yt}?playsinline=1&rel=0&modestbranding=1")
    });
    let open_label = if embed.is_some() { theme.t("Open in YouTube") } else { theme.t("Open in browser") };
    let delete_label = if confirm_delete() { theme.t("Tap again to delete") } else { theme.t("Delete video") };
    let delete_tone = if confirm_delete() { Tone::Coral } else { Tone::Neutral };
    let kicker = if is_file { theme.t("On your phone").to_string() } else { video.site.clone().unwrap_or_default() };
    let input_class = format!(
        "flex-1 h-11 rounded-xl border px-3 text-sm outline-none {} {} {}",
        theme.deep(),
        theme.line(),
        theme.text()
    );
    let open_class = format!(
        "h-11 rounded-xl border flex items-center justify-center gap-2 text-sm font-bold {} {}",
        theme.line(),
        theme.text()
    );
    let (id_rename, id_delete) = (video.id.clone(), video.id.clone());
    let current_title = video.title.clone();
    let src = videos::video_url(&video.id);
    let line_now: Option<String> = {
        let c = cues.read();
        videos::cue_at(&c, now_ms()).map(|i| c[i].text.clone())
    };
    let has_cues = !cues.read().is_empty();
    let has_timed = cues.read().iter().any(|c| c.end_ms > 0);
    let no_subs_hint = if is_file {
        theme.t("Put an Italian .srt file with the same name next to the video, or paste the subtitles or a transcript here. Then the app shows the episode's words and how much you understood.")
    } else {
        theme.t("Paste the subtitles or a transcript, and the app shows the video's words and how much you understood.")
    };
    let paste_label = if has_cues { theme.t("Replace subtitles") } else { theme.t("Paste subtitles or a transcript") };
    let subs_label = if subs_on() { theme.t("Subtitles on") } else { theme.t("Subtitles off") };

    // leaving: save what you heard, where you are, and this watch's score
    let close_id = video.id.clone();
    let close = move |_: ()| {
        let text = std::mem::take(&mut *pending.write());
        videos::record_heard(&close_id, &text);
        if is_file {
            pause_video(*native.peek());
            crate::android_bridge::video_close();
        }
        if !heard.peek().0.is_empty() || (!is_file && !report.peek().words.is_empty()) {
            videos::save_score(&close_id);
        }
        on_close.call(());
    };

    let whisper_id = video.id.clone();
    let stream_url = video.location.clone();
    let gate_id = video.id.clone();
    let native_gate_id = video.id.clone();
    // minutes unlocked ahead of where you are
    let ahead = {
        let w = watch.read();
        let from = now_ms() / 60_000;
        (from..from + 600).take_while(|m| w.unlocked.contains(m)).count() as u32
    };
    let watch_line = if watch.read().owned {
        theme.t("Yours: watch it any time").to_string()
    } else {
        theme.t("{n} min unlocked ahead · {b} spare in your bag").replace("{n}", &ahead.to_string()).replace("{b}", &watch.read().bag.to_string())
    };
    let paste_id = video.id.clone();
    let save_paste = move |_: MouseEvent| {
        match videos::save_pasted(&paste_id, &paste_text()) {
            Ok(n) if n > 0 => {
                cues.set(videos::load_cues(&paste_id));
                report.set(store::read(|c| videos::report(c, &paste_id)).unwrap_or_default());
                note.set(Some(theme.t("Saved {n} lines.").replace("{n}", &n.to_string())));
                paste_text.set(String::new());
                pasting.set(false);
            }
            _ => note.set(Some(theme.t("Nothing to save: paste the subtitles or the words first.").to_string())),
        }
    };
    let add_id = video.id.clone();
    let add_words = move |_: MouseEvent| {
        let n = videos::add_new_words(&add_id);
        note.set(Some(theme.t("{n} new words are up next in your Vault.").replace("{n}", &n.to_string())));
        crate::sfx::play(crate::sfx::Cue::Coins);
    };

    rsx! {
        div { class: format!("fixed inset-0 z-50 overflow-y-auto {} {}", theme.bg(), theme.text()),
            // Android's player sits over this space
            if native() {
                div { style: format!("height: {NATIVE_PERCENT}vh") }
            }
            ScreenHeader {
                title: video.title.clone(),
                kicker,
                size: Size::Sm,
                sticky: !native(),
                on_back: close,
            }
            div { class: "px-4 pb-28 flex flex-col gap-4",
                if is_file && native() {
                    if let Some((m , t)) = gate() {
                        div { class: "relative h-72 rounded-2xl overflow-hidden",
                            crate::shop::WatchGate {
                                video_id: video.id.clone(),
                                minute: m,
                                total: t,
                                on_unlocked: move |_| {
                                    watch.set(crate::shop::watch_state(&native_gate_id));
                                    gate.set(None);
                                    play_video(true);
                                },
                            }
                        }
                    }
                    if let Some(code) = native_problem() {
                        Card {
                            tone: Tone::Coral,
                            variant: CardVariant::Tinted,
                            size: Size::Sm,
                            title: theme.t("Android couldn't play this file"),
                            subtitle: theme.t("Its picture or sound format may not work on this phone (code {c}).").replace("{c}", &code),
                        }
                    }
                } else if is_file {
                    div { class: "relative flex flex-col overflow-hidden rounded-2xl bg-black",
                        if let Some((m , t)) = gate() {
                            crate::shop::WatchGate {
                                video_id: video.id.clone(),
                                minute: m,
                                total: t,
                                on_unlocked: move |_| {
                                    watch.set(crate::shop::watch_state(&gate_id));
                                    gate.set(None);
                                    play_video(false);
                                },
                            }
                        }
                        video {
                            id: "ep-video",
                            class: "w-full",
                            style: "aspect-ratio: 16 / 9",
                            src: "{src}",
                            controls: true,
                            "playsinline": "true",
                            preload: "metadata",
                        }
                        if subs_on() && has_timed {
                            div { class: "min-h-12 px-4 py-2 flex items-center justify-center text-center text-white text-base font-semibold",
                                if let Some(line) = line_now {
                                    "{line}"
                                }
                            }
                        }
                    }
                }
                if is_file {
                    p { class: format!("text-xs text-center {}", theme.muted()), "{watch_line}" }
                    if has_timed {
                        Button {
                            label: subs_label,
                            icon: rsx! { FileText { class: "size-4" } },
                            variant: ButtonVariant::Ghost,
                            size: Size::Sm,
                            onclick: move |_| subs_on.set(!subs_on()),
                        }
                    }
                } else if let Some(src) = embed {
                    div { class: "relative w-full overflow-hidden rounded-2xl bg-black", style: "aspect-ratio: 16 / 9",
                        iframe {
                            class: "absolute inset-0 w-full h-full",
                            src: src,
                            title: video.title.clone(),
                            "allow": "autoplay; encrypted-media; picture-in-picture; fullscreen",
                            "allowfullscreen": "true",
                            "referrerpolicy": "strict-origin",
                            "frameborder": "0",
                        }
                    }
                } else {
                    Card {
                        icon: rsx! { ExternalLink { class: "size-5" } },
                        title: theme.t("This link opens in your browser"),
                    }
                }

                if !is_file {
                    Button {
                        label: theme.t("Watch in Stream and listen along"),
                        icon: rsx! { TvMinimalPlay { class: "size-4" } },
                        tone: Tone::Blue,
                        full_width: true,
                        onclick: move |_| {
                            *STREAM_OPEN.write() = Some(stream_url.clone());
                            on_close.call(());
                        },
                    }
                    a { class: open_class, href: video.location.clone(), target: "_blank", rel: "noopener",
                        ExternalLink { class: "size-4" }
                        {open_label}
                    }
                }

                if let Some(n) = note() {
                    Card {
                        tone: Tone::Green,
                        variant: CardVariant::Tinted,
                        size: Size::Sm,
                        title: n,
                        on_dismiss: move |_| note.set(None),
                    }
                }

                // the episode's words
                if has_cues {
                    EpisodeWords { report: report(), is_file, on_add: add_words }
                } else if !pasting() {
                    Card {
                        tone: Tone::Purple,
                        icon: rsx! { FileText { class: "size-5" } },
                        title: theme.t("No subtitles yet"),
                        subtitle: no_subs_hint,
                    }
                    if is_file {
                        crate::transcribe::ListenForWords {
                            target: crate::transcribe::Target::Video,
                            id: video.id.clone(),
                            path: video.location.clone(),
                            on_done: move |_| {
                                cues.set(videos::load_cues(&whisper_id));
                                report.set(store::read(|c| videos::report(c, &whisper_id)).unwrap_or_default());
                            },
                        }
                    }
                }
                if pasting() {
                    div { class: "flex flex-col gap-2",
                        p { class: format!("text-xs {}", theme.muted()), {theme.t("Paste subtitles (.srt) or a transcript, one line per line.")} }
                        textarea {
                            class: format!("w-full h-56 rounded-xl border p-3 text-sm bg-transparent {}", theme.line()),
                            value: "{paste_text}",
                            oninput: move |e| paste_text.set(e.value()),
                        }
                        div { class: "flex gap-2",
                            Button { label: theme.t("Save"), tone: Tone::Green, onclick: save_paste }
                            Button { label: theme.t("Cancel"), variant: ButtonVariant::Outline, tone: Tone::Neutral, onclick: move |_| pasting.set(false) }
                        }
                    }
                } else {
                    Button {
                        label: paste_label,
                        icon: rsx! { FileText { class: "size-4" } },
                        variant: ButtonVariant::Outline,
                        full_width: true,
                        onclick: move |_| pasting.set(true),
                    }
                }

                if renaming() {
                    div { class: "flex gap-2",
                        input {
                            class: input_class,
                            r#type: "text",
                            value: new_title(),
                            oninput: move |e| new_title.set(e.value()),
                        }
                        Button {
                            label: theme.t("Save"),
                            disabled: new_title().trim().is_empty(),
                            onclick: move |_| {
                                let title = new_title();
                                store::write(|tx| library::rename_video(tx, &id_rename, &title));
                                renaming.set(false);
                                data.refresh_after_media();
                            },
                        }
                    }
                } else {
                    Button {
                        label: theme.t("Rename"),
                        icon: rsx! { Pencil { class: "size-4" } },
                        variant: ButtonVariant::Outline,
                        full_width: true,
                        onclick: move |_| {
                            new_title.set(current_title.clone());
                            renaming.set(true);
                        },
                    }
                }

                Button {
                    label: delete_label,
                    icon: rsx! { Trash2 { class: "size-4" } },
                    variant: ButtonVariant::Ghost,
                    tone: delete_tone,
                    full_width: true,
                    onclick: move |_| {
                        if confirm_delete() {
                            // the file itself stays on the phone
                            store::write(|tx| {
                                videos::forget(tx, &id_delete)?;
                                library::delete_video(tx, &id_delete)
                            });
                            on_close.call(());
                        } else {
                            confirm_delete.set(true);
                        }
                    },
                }
            }
        }
    }
}

// ─── Episode words ─────────────────────────────────────────────────────────

/// How much of the episode you understood, and its words by where you stand.
#[component]
pub fn EpisodeWords(report: EpisodeReport, is_file: bool, on_add: EventHandler<MouseEvent>) -> Element {
    let theme = use_theme();
    let new_words: Vec<(String, u32)> = report.new_words().iter().map(|w| (w.text.clone(), w.count)).collect();
    let learning: Vec<(String, u32)> = report.learning().iter().map(|w| (w.text.clone(), w.count)).collect();
    let known_n = report.known().len();
    let pct = report.understood;
    let headline = theme.t("You understand {p}% of this episode's words").replace("{p}", &pct.to_string());
    let change = match (report.first, report.watches) {
        (Some(first), w) if w > 1 => {
            let d = pct as i64 - first as i64;
            let sign = if d >= 0 { "+" } else { "" };
            Some(theme.t("First watch {f}% · now {p}% ({d})").replace("{f}", &first.to_string()).replace("{p}", &pct.to_string()).replace("{d}", &format!("{sign}{d}")))
        }
        (Some(_), _) => Some(theme.t("Your first score for this episode is saved").to_string()),
        (None, _) => None,
    };
    let heard_line = if is_file && report.heard_total() > 0 {
        Some(theme.t("Heard along: {n} different words so far").replace("{n}", &report.heard_total().to_string()))
    } else {
        None
    };
    let bar_style = format!("width: {pct}%");
    let new_title = fill(theme.t("New to you · {n}"), new_words.len() as u32);
    let learning_title = fill(theme.t("Learning · {n}"), learning.len() as u32);
    let known_line = fill(theme.t("You know {n} of its words well"), known_n as u32);
    let chip = format!("px-2.5 py-1 rounded-full text-sm {}", theme.surface());

    rsx! {
        div { class: format!("flex flex-col gap-3 rounded-2xl p-4 border {} {}", theme.surface(), theme.line()),
            p { class: "text-xs font-bold tracking-widest uppercase text-purple-400", {theme.t("Episode words")} }
            p { class: "text-lg font-extrabold", "{headline}" }
            div { class: format!("h-2 rounded-full overflow-hidden {}", theme.deep()),
                div { class: "h-full rounded-full bg-gradient-to-r from-purple-500 to-pink-500 transition-all", style: bar_style }
            }
            if let Some(c) = change {
                p { class: format!("text-sm font-semibold {}", theme.tone(Tone::Green).fg), "{c}" }
            }
            if let Some(h) = heard_line {
                p { class: format!("text-xs {}", theme.muted()), "{h}" }
            }

            if !new_words.is_empty() {
                p { class: "font-bold pt-1", "{new_title}" }
                div { class: "flex flex-wrap gap-1.5",
                    for (text , count) in new_words.iter().take(30).cloned() {
                        span { key: "{text}", class: chip.clone(), "{text} ×{count}" }
                    }
                }
                Button {
                    label: theme.t("Add new words to the Vault"),
                    tone: Tone::Purple,
                    full_width: true,
                    onclick: move |e| on_add.call(e),
                }
            }
            if !learning.is_empty() {
                p { class: "font-bold pt-1", "{learning_title}" }
                div { class: "flex flex-wrap gap-1.5",
                    for (text , count) in learning.iter().take(30).cloned() {
                        span { key: "{text}", class: chip.clone(), "{text} ×{count}" }
                    }
                }
            }
            p { class: format!("text-sm {}", theme.muted()), "{known_line}" }
        }
    }
}
