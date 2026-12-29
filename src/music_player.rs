//! The music player that keeps playing.
//!
//! Songs play through Android's own MediaPlayer, not the page, so the music
//! goes on when you leave the Music page, switch to another app or turn the
//! screen off. While a song plays:
//! * a small bar sits above the bottom menu on every screen (play/pause,
//!   open the full player, stop);
//! * Android shows a "Now playing" notification; tapping it brings you back.
//!
//! The full-screen player (lyrics) is the Music page's `SongPlayer`, opened
//! over any screen from here (`MusicDock`, in main.rs).
//!
//! Controls everywhere (Kotlin bridge, android/MainActivity.kt): lock screen,
//! notification buttons, earbuds, Bluetooth, the car and the watch; other
//! apps pause when a song starts, and we pause for calls or when headphones
//! are unplugged.

use std::sync::Mutex;

use dioxus::prelude::*;
use icons::{ChevronRight, Music, Pause, Play, X};

use crate::components::*;
use crate::songs::{self, Song};

/// The song loaded in the player (playing or paused).
pub static NOW: GlobalSignal<Option<Song>> = Signal::global(|| None);
/// Is the full-screen player open?
pub static OPEN: GlobalSignal<bool> = Signal::global(|| false);
/// Where the song is, refreshed a few times a second.
pub static STATE: GlobalSignal<PlayState> = Signal::global(PlayState::default);

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct PlayState {
    pub position: f64,
    pub length: f64,
    pub playing: bool,
}

/// What plays next: the list you started from (a playlist, All, Imported).
/// When a song ends, the next one starts by itself.
pub static QUEUE: GlobalSignal<Vec<Song>> = Signal::global(Vec::new);

/// The last thing that stopped a song from playing, shown on screen.
pub static PLAY_ERROR: GlobalSignal<Option<String>> = Signal::global(|| None);

/// Did the learner pause it (as opposed to the song ending)?
static PAUSED_BY_YOU: Mutex<bool> = Mutex::new(false);

// ---------- what the screens call ----------

/// Play a song from where you left it, and open the full player.
pub fn play(song: Song) {
    let same = (*NOW.peek()).as_ref().is_some_and(|s| s.id == song.id);
    if !same {
        save_spot();
        let start = song.position_sec;
        // a finished song starts again from the top
        let start = match song.duration_sec {
            Some(d) if start >= d - 2.0 => 0.0,
            _ => start,
        };
        match engine::load(&song.path, (start * 1000.0) as i32) {
            Ok(()) => {
                songs::mark_played(&song.id);
                *PAUSED_BY_YOU.lock().unwrap_or_else(|e| e.into_inner()) = false;
                *STATE.write() = PlayState { position: start, length: song.duration_sec.unwrap_or(0.0), playing: true };
                // our song takes the sound: other apps pause
                crate::android_bridge::request_focus();
                *NOW.write() = Some(song.clone());
                show_now(&song, true);
            }
            Err(e) => {
                eprintln!("music: {e}");
                *PLAY_ERROR.write() = Some(e);
                return;
            }
        }
    } else if !STATE.peek().playing {
        toggle();
    }
    *OPEN.write() = true;
}

/// Play `id` from `list`; the rest of the list follows by itself.
pub fn play_queue(list: Vec<Song>, id: &str) {
    let song = list.iter().find(|s| s.id == id).cloned();
    *QUEUE.write() = list;
    if let Some(song) = song {
        play(song);
    }
}

fn queue_step(by: i32) -> Option<Song> {
    let now = (*NOW.peek()).clone()?;
    let q = QUEUE.peek();
    let at = q.iter().position(|s| s.id == now.id)? as i32;
    let to = at + by;
    if to < 0 || to as usize >= q.len() {
        return None;
    }
    q.get(to as usize).cloned()
}

/// The next song in the list (nothing after the last one).
pub fn next() -> bool {
    match queue_step(1) {
        Some(song) => {
            let open = *OPEN.peek();
            play(song);
            *OPEN.write() = open;
            true
        }
        None => false,
    }
}

/// Back to the start of this song, or (in the first 3 seconds) the one before.
pub fn previous() {
    if STATE.peek().position > 3.0 {
        seek(0.0);
        return;
    }
    if let Some(song) = queue_step(-1) {
        let open = *OPEN.peek();
        play(song);
        *OPEN.write() = open;
    } else {
        seek(0.0);
    }
}

pub fn has_next() -> bool {
    queue_step(1).is_some()
}

/// Play or pause.
pub fn toggle() {
    let Some(song) = (*NOW.peek()).clone() else { return };
    let playing = STATE.peek().playing;
    if playing {
        engine::pause();
        *PAUSED_BY_YOU.lock().unwrap_or_else(|e| e.into_inner()) = true;
        save_spot();
    } else {
        crate::android_bridge::request_focus();
        engine::resume();
        *PAUSED_BY_YOU.lock().unwrap_or_else(|e| e.into_inner()) = false;
    }
    STATE.write().playing = !playing;
    show_now(&song, !playing);
}

/// Jump to a time in the song (seconds), and keep playing.
pub fn seek(sec: f64) {
    if NOW.peek().is_none() {
        return;
    }
    let length = STATE.peek().length;
    let to = if length > 0.0 { sec.clamp(0.0, length) } else { sec.max(0.0) };
    engine::seek((to * 1000.0) as i32);
    STATE.write().position = to;
    if !STATE.peek().playing {
        toggle();
    } else if let Some(song) = (*NOW.peek()).clone() {
        show_now(&song, true);
    }
}

/// Back or forward a few seconds.
pub fn skip(by: f64) {
    let at = STATE.peek().position;
    seek(at + by);
}

/// Stop the music and put the player away.
pub fn stop() {
    save_spot();
    engine::release();
    engine::hide_notification();
    crate::android_bridge::music_stop();
    *NOW.write() = None;
    *OPEN.write() = false;
    *STATE.write() = PlayState::default();
}

/// Stop, if this is the song playing (it's being removed).
pub fn forget(id: &str) {
    if (*NOW.peek()).as_ref().is_some_and(|s| s.id == id) {
        engine::release();
        engine::hide_notification();
        crate::android_bridge::music_stop();
        *NOW.write() = None;
        *OPEN.write() = false;
        *STATE.write() = PlayState::default();
    }
}

/// Close the full player; the music goes on.
pub fn hide() {
    *OPEN.write() = false;
    save_spot();
}

/// The lock screen, notification buttons, earbuds and car (Kotlin bridge);
/// the old plain notification if the bridge isn't there.
fn show_now(song: &Song, playing: bool) {
    let artist = song.artist.clone().unwrap_or_else(|| song.folder_name.clone());
    let st = *STATE.peek();
    let shown = crate::android_bridge::music_update(
        &song.title,
        &artist,
        (st.length * 1000.0) as i64,
        (st.position * 1000.0) as i64,
        playing,
        has_next(),
    );
    if !shown {
        engine::show_notification(&song.title, &artist, playing);
    }
}

/// A button pressed on the lock screen, notification, earbuds, car or watch.
fn handle_command(cmd: &str) {
    let playing = STATE.peek().playing;
    match cmd {
        "play" if !playing => toggle(),
        "pause" if playing => toggle(),
        "next" => {
            next();
        }
        "prev" => previous(),
        "stop" => stop(),
        other => {
            if let Some(ms) = other.strip_prefix("seek:").and_then(|v| v.parse::<f64>().ok()) {
                seek(ms / 1000.0);
            }
        }
    }
}

fn save_spot() {
    if let Some(song) = (*NOW.peek()).as_ref() {
        songs::save_position(&song.id, STATE.peek().position);
    }
}

// ---------- on screen ----------

/// Put once in App (main.rs): keeps the time up to date, shows the bar while
/// a song is loaded, and the full player when it's open.
#[component]
pub fn MusicDock() -> Element {
    let theme = use_theme();
    use_hook(|| {
        spawn(async move {
        use futures_util::StreamExt;
        // one clock thread for the whole app: a tick every quarter second
        let (tx, mut ticker) = futures_channel::mpsc::unbounded::<()>();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if tx.unbounded_send(()).is_err() {
                break;
            }
        });
        let mut ticks = 0u32;
        // ticks the song should be moving but isn't, or the player can't be read
        let (mut stuck, mut blind, mut last_pos) = (0u32, 0u32, -1i32);
        while ticker.next().await.is_some() {
            // buttons pressed on the lock screen, notification, earbuds, car or watch
            while let Some(cmd) = crate::android_bridge::next_command() {
                handle_command(&cmd);
            }
            if NOW.peek().is_none() {
                stuck = 0;
                blind = 0;
                continue;
            }
            let status = engine::status();
            if status.is_none() {
                blind += 1;
                if blind == 12 {
                    *PLAY_ERROR.write() = Some("the phone's player stopped answering".into());
                }
            } else {
                blind = 0;
            }
            if let Some((pos, _, _)) = status {
                if STATE.peek().playing && !*PAUSED_BY_YOU.lock().unwrap_or_else(|e| e.into_inner()) && pos == last_pos {
                    stuck += 1;
                    if stuck == 16 {
                        *PLAY_ERROR.write() = Some("the phone's player loaded the song but it isn't moving".into());
                    }
                } else {
                    stuck = 0;
                }
                last_pos = pos;
            }
            if let Some((pos, len, playing)) = status {
                let pos = pos as f64 / 1000.0;
                let len = len as f64 / 1000.0;
                let paused_by_you = *PAUSED_BY_YOU.lock().unwrap_or_else(|e| e.into_inner());
                // the song ended by itself: back to the top, paused
                if !playing && !paused_by_you && len > 0.0 && pos >= len - 0.6 {
                    if let Some(song) = (*NOW.peek()).clone() {
                        songs::save_position(&song.id, 0.0);
                    }
                    // the next song in the list starts by itself (hands-free while driving)
                    if next() {
                        continue;
                    }
                    engine::seek(0);
                    *PAUSED_BY_YOU.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    *STATE.write() = PlayState { position: 0.0, length: len, playing: false };
                    if let Some(song) = (*NOW.peek()).clone() {
                        show_now(&song, false);
                    }
                    continue;
                }
                let next = PlayState { position: pos, length: if len > 0.0 { len } else { STATE.peek().length }, playing };
                if *STATE.peek() != next {
                    *STATE.write() = next;
                }
                ticks += 1;
                if ticks % 20 == 0 && playing {
                    save_spot();
                }
            }
        }
        });
    });

    if let Some(problem) = PLAY_ERROR() {
        let line = theme.t("This song won't play: {e}").replace("{e}", &problem);
        return rsx! {
            div { class: "fixed left-3 right-3 bottom-20 z-50 rounded-2xl px-4 py-3 bg-red-600 text-white text-sm flex items-start gap-3 shadow-lg",
                span { class: "flex-1 break-words", "{line}" }
                button { class: "p-1", onclick: move |_| *PLAY_ERROR.write() = None, X { class: "size-4" } }
            }
        };
    }
    let song = NOW();
    let open = OPEN();
    match song {
        Some(song) if open => rsx! {
            // keyed: a new song opens a fresh player (and looks up its lyrics)
            crate::pages::SongPlayer { key: "{song.id}", song }
        },
        Some(song) => rsx! {
            MiniBar { song }
        },
        None => rsx! {},
    }
}

/// The small "now playing" bar above the bottom menu.
#[component]
fn MiniBar(song: Song) -> Element {
    let theme = use_theme();
    let state = STATE();
    let share = if state.length > 0.0 { (state.position / state.length * 100.0).clamp(0.0, 100.0) } else { 0.0 };
    let who = song.artist.clone().unwrap_or_else(|| song.folder_name.clone());
    let title = song.title.clone();
    let note_class = if state.playing { "size-5 animate-pulse" } else { "size-5" };
    let icon = if state.playing { rsx! { Pause { class: "size-5" } } } else { rsx! { Play { class: "size-5" } } };

    rsx! {
        div { class: format!("fixed left-3 right-3 bottom-20 z-40 rounded-2xl shadow-lg overflow-hidden border {} {}", theme.surface(), theme.line()),
            div { class: "flex items-center gap-3 px-3 py-2",
                // the song: opens the full player
                button {
                    class: "flex-1 min-w-0 flex items-center gap-3 text-left",
                    onclick: move |_| *OPEN.write() = true,
                    span { class: format!("size-9 shrink-0 rounded-xl flex items-center justify-center {}", theme.tone(Tone::Pink).soft),
                        Music { class: note_class }
                    }
                    span { class: "min-w-0 flex flex-col",
                        span { class: "text-sm font-semibold truncate", "{title}" }
                        span { class: format!("text-xs truncate {}", theme.muted()), "{who}" }
                    }
                }
                button {
                    class: format!("size-10 shrink-0 rounded-full flex items-center justify-center {}", theme.tone(Tone::Pink).fill),
                    onclick: move |_| toggle(),
                    {icon}
                }
                if has_next() {
                    button {
                        class: format!("p-1 shrink-0 {}", theme.muted()),
                        onclick: move |_| {
                            next();
                        },
                        ChevronRight { class: "size-5" }
                    }
                }
                button {
                    class: format!("p-1 shrink-0 {}", theme.muted()),
                    onclick: move |_| stop(),
                    X { class: "size-5" }
                }
            }
            div { class: "h-0.5 bg-pink-500 transition-all", style: "width: {share}%" }
        }
    }
}

// ---------- Android's MediaPlayer and the notification ----------

#[cfg(target_os = "android")]
mod engine {
    use std::sync::Mutex;

    use jni::objects::{GlobalRef, JObject, JValue};
    use jni::{JNIEnv, JavaVM};

    static PLAYER: Mutex<Option<GlobalRef>> = Mutex::new(None);
    static ASKED_NOTIFICATIONS: Mutex<bool> = Mutex::new(false);

    const PARTIAL_WAKE_LOCK: i32 = 1; // keeps the CPU awake while it plays, screen off
    const CHANNEL: &str = "music";
    const NOTE_ID: i32 = 7001;
    const IMPORTANCE_LOW: i32 = 2; // shows, without a sound
    const FLAG_UPDATE_CURRENT: i32 = 0x0800_0000;
    const FLAG_IMMUTABLE: i32 = 0x0400_0000;

    /// Run `f` with the JNI env and the app's context. A Java exception is
    /// cleared and turned into an error, so later calls still work.
    fn with_env<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> Result<T, String> {
        let ctx = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
        let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
        let context = unsafe { JObject::from_raw(ctx.context().cast()) };
        let out = f(&mut env, &context);
        if env.exception_check().unwrap_or(false) {
            return Err(java_error(&mut env));
        }
        out.map_err(|e| e.to_string())
    }

    /// Clear the pending Java exception and return its message.
    fn java_error(env: &mut JNIEnv) -> String {
        let thrown = env.exception_occurred().ok();
        let _ = env.exception_clear();
        thrown
            .and_then(|t| {
                let s = env.call_method(&t, "toString", "()Ljava/lang/String;", &[]).ok()?.l().ok()?;
                let _ = env.exception_clear();
                env.get_string(&jni::objects::JString::from(s)).ok().map(String::from)
            })
            .unwrap_or_else(|| "java exception".into())
    }

    fn lock() -> std::sync::MutexGuard<'static, Option<GlobalRef>> {
        PLAYER.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Call a no-argument method on the player.
    fn call(name: &str) {
        let guard = lock();
        if let Some(player) = guard.as_ref() {
            let _ = with_env(|env, _| {
                env.call_method(player.as_obj(), name, "()V", &[])?;
                Ok(())
            });
        }
    }

    fn get_int(name: &str) -> Option<i32> {
        let guard = lock();
        let player = guard.as_ref()?;
        with_env(|env, _| env.call_method(player.as_obj(), name, "()I", &[])?.i()).ok()
    }

    fn get_bool(name: &str) -> Option<bool> {
        let guard = lock();
        let player = guard.as_ref()?;
        with_env(|env, _| env.call_method(player.as_obj(), name, "()Z", &[])?.z()).ok()
    }

    pub fn load(path: &str, start_ms: i32) -> Result<(), String> {
        release();
        let player = with_env(|env, context| {
            let mp = env.new_object("android/media/MediaPlayer", "()V", &[])?;
            let p = env.new_string(path)?;
            env.call_method(&mp, "setDataSource", "(Ljava/lang/String;)V", &[JValue::Object(&p)])?;
            // keeps playing with the screen off; skipped if Android says no
            if env
                .call_method(&mp, "setWakeMode", "(Landroid/content/Context;I)V", &[JValue::Object(context), JValue::Int(PARTIAL_WAKE_LOCK)])
                .is_err()
            {
                let _ = env.exception_clear();
            }
            env.call_method(&mp, "prepare", "()V", &[])?;
            if start_ms > 0 {
                env.call_method(&mp, "seekTo", "(I)V", &[JValue::Int(start_ms)])?;
            }
            env.call_method(&mp, "start", "()V", &[])?;
            env.new_global_ref(&mp)
        })?;
        *lock() = Some(player);
        Ok(())
    }

    pub fn pause() {
        call("pause");
    }

    pub fn resume() {
        call("start");
    }

    pub fn seek(ms: i32) {
        let guard = lock();
        if let Some(player) = guard.as_ref() {
            let _ = with_env(|env, _| {
                env.call_method(player.as_obj(), "seekTo", "(I)V", &[JValue::Int(ms)])?;
                Ok(())
            });
        }
    }

    pub fn release() {
        let old = lock().take();
        if let Some(player) = old {
            let _ = with_env(|env, _| {
                env.call_method(player.as_obj(), "stop", "()V", &[])?;
                Ok(())
            });
            let _ = with_env(|env, _| {
                env.call_method(player.as_obj(), "release", "()V", &[])?;
                Ok(())
            });
        }
    }

    /// (position ms, length ms, playing)
    pub fn status() -> Option<(i32, i32, bool)> {
        let pos = get_int("getCurrentPosition")?;
        let len = get_int("getDuration")?;
        let playing = get_bool("isPlaying")?;
        Some((pos, len, playing))
    }

    /// "Now playing" in Android's notifications; tapping it opens the app.
    pub fn show_notification(title: &str, artist: &str, playing: bool) {
        // Android 13+ asks before an app may show notifications: once
        {
            let mut asked = ASKED_NOTIFICATIONS.lock().unwrap_or_else(|e| e.into_inner());
            if !*asked {
                *asked = true;
                let _ = crate::permissions::ask_for_notifications();
            }
        }
        let text = if playing { artist.to_string() } else { format!("{artist} · ❚❚") };
        let _ = with_env(|env, context| {
            let manager = notification_manager(env, context)?;
            // the channel (Android 8+); creating it again changes nothing
            let id = env.new_string(CHANNEL)?;
            let name = env.new_string("Music")?;
            let channel = env.new_object(
                "android/app/NotificationChannel",
                "(Ljava/lang/String;Ljava/lang/CharSequence;I)V",
                &[JValue::Object(&id), JValue::Object(&name), JValue::Int(IMPORTANCE_LOW)],
            )?;
            env.call_method(&manager, "createNotificationChannel", "(Landroid/app/NotificationChannel;)V", &[JValue::Object(&channel)])?;

            // the app's own icon
            let info = env.call_method(context, "getApplicationInfo", "()Landroid/content/pm/ApplicationInfo;", &[])?.l()?;
            let icon = env.get_field(&info, "icon", "I")?.i()?;

            // tapping it opens the app
            let pm = env.call_method(context, "getPackageManager", "()Landroid/content/pm/PackageManager;", &[])?.l()?;
            let package = env.call_method(context, "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
            let launch = env
                .call_method(&pm, "getLaunchIntentForPackage", "(Ljava/lang/String;)Landroid/content/Intent;", &[JValue::Object(&package)])?
                .l()?;
            let tap = if launch.is_null() {
                JObject::null()
            } else {
                env.call_static_method(
                    "android/app/PendingIntent",
                    "getActivity",
                    "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
                    &[JValue::Object(context), JValue::Int(0), JValue::Object(&launch), JValue::Int(FLAG_UPDATE_CURRENT | FLAG_IMMUTABLE)],
                )?
                .l()?
            };

            let builder = env.new_object(
                "android/app/Notification$Builder",
                "(Landroid/content/Context;Ljava/lang/String;)V",
                &[JValue::Object(context), JValue::Object(&id)],
            )?;
            let b = "Landroid/app/Notification$Builder;";
            let t = env.new_string(title)?;
            let a = env.new_string(&text)?;
            env.call_method(&builder, "setSmallIcon", format!("(I){b}"), &[JValue::Int(icon)])?;
            env.call_method(&builder, "setContentTitle", format!("(Ljava/lang/CharSequence;){b}"), &[JValue::Object(&t)])?;
            env.call_method(&builder, "setContentText", format!("(Ljava/lang/CharSequence;){b}"), &[JValue::Object(&a)])?;
            env.call_method(&builder, "setOnlyAlertOnce", format!("(Z){b}"), &[JValue::Bool(1)])?;
            if !tap.is_null() {
                env.call_method(&builder, "setContentIntent", format!("(Landroid/app/PendingIntent;){b}"), &[JValue::Object(&tap)])?;
            }
            let note = env.call_method(&builder, "build", "()Landroid/app/Notification;", &[])?.l()?;
            env.call_method(&manager, "notify", "(ILandroid/app/Notification;)V", &[JValue::Int(NOTE_ID), JValue::Object(&note)])?;
            Ok(())
        });
    }

    pub fn hide_notification() {
        let _ = with_env(|env, context| {
            let manager = notification_manager(env, context)?;
            env.call_method(&manager, "cancel", "(I)V", &[JValue::Int(NOTE_ID)])?;
            Ok(())
        });
    }

    fn notification_manager<'a>(env: &mut JNIEnv<'a>, context: &JObject) -> jni::errors::Result<JObject<'a>> {
        let service = env.new_string("notification")?;
        env.call_method(context, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&service)])?.l()
    }
}

/// Off Android (build checks): a quiet stand-in.
#[cfg(not(target_os = "android"))]
mod engine {
    pub fn load(_path: &str, _start_ms: i32) -> Result<(), String> {
        Ok(())
    }
    pub fn pause() {}
    pub fn resume() {}
    pub fn seek(_ms: i32) {}
    pub fn release() {}
    pub fn status() -> Option<(i32, i32, bool)> {
        None
    }
    pub fn show_notification(_title: &str, _artist: &str, _playing: bool) {}
    pub fn hide_notification() {}
}
