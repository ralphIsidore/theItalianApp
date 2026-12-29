//! The bridge to our own Kotlin code (android/MainActivity.kt, shipped
//! through Dioxus.toml `android_main_activity`).
//!
//! Step 1, the test: Settings shows whether Rust can find and call
//! `ItalianBridge.ping()` (it can: Android 17).
//! Step 2, music controls: a media session (lock screen, notification
//! buttons, earbuds, car, watch), audio focus (other apps pause; we pause
//! for calls) and "headphones unplugged → pause". Buttons become text
//! commands that music_player.rs reads four times a second.
//! Step 3, Stream: a real browser (ItalianBrowser) over the top of the
//! screen, and the sound of its video for listening along (stream.rs).
//! Step 4: your own videos (MKV too) in Android's own player (ItalianVideo).
//! Next: scheduled notifications.
//!
//! App classes aren't visible to a Rust thread's default class loader, so
//! the class is loaded through the app's own class loader.

use dioxus::prelude::*;

use crate::components::*;

/// Ask the Kotlin side for its hello. Err says what went wrong.
pub fn ping() -> Result<String, String> {
    platform::ping()
}

// ---------- music controls (step 2) ----------

/// Show the song on the lock screen / notification with its buttons, and
/// let earbuds, the car and the watch control it. False if the bridge
/// isn't there (then the old plain notification is used).
pub fn music_update(title: &str, artist: &str, duration_ms: i64, position_ms: i64, playing: bool, has_next: bool) -> bool {
    platform::music_update(title, artist, duration_ms, position_ms, playing, has_next)
}

/// The music stopped: take the notification and controls away.
pub fn music_stop() {
    platform::music_stop()
}

/// Ask Android for the sound, so other apps (YouTube…) pause.
pub fn request_focus() -> bool {
    platform::request_focus()
}

// ---------- the status bar ----------

/// "rgb(15, 23, 42)" or "rgba(15, 23, 42, 1)" → (r, g, b).
pub fn parse_css_rgb(css: &str) -> Option<(u8, u8, u8)> {
    let inner = css.trim().split_once('(')?.1.trim_end_matches(')');
    let mut parts = inner.split(',').map(|p| p.trim());
    let r = parts.next()?.parse::<f32>().ok()?;
    let g = parts.next()?.parse::<f32>().ok()?;
    let b = parts.next()?.parse::<f32>().ok()?;
    if let Some(a) = parts.next() {
        if a.parse::<f32>().ok()? < 0.5 {
            return None; // see-through: not a colour to copy
        }
    }
    Some((r.clamp(0.0, 255.0) as u8, g.clamp(0.0, 255.0) as u8, b.clamp(0.0, 255.0) as u8))
}

/// Light icons on a dark colour, dark icons on a light one.
pub fn wants_light_icons((r, g, b): (u8, u8, u8)) -> bool {
    let lum = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
    lum < 140.0
}

/// The page's colour at the very top, every second and a half.
const TOP_COLOUR_JS: &str = r#"
function topColour() {
  var el = document.elementFromPoint(window.innerWidth / 2, 3);
  while (el) {
    var c = getComputedStyle(el).backgroundColor;
    if (c && c !== 'transparent' && c !== 'rgba(0, 0, 0, 0)') return c;
    el = el.parentElement;
  }
  return getComputedStyle(document.body).backgroundColor;
}
dioxus.send(topColour());
setInterval(function () { dioxus.send(topColour()); }, 1500);
await new Promise(function () {});
"#;

/// Mounted once in App: the status bar and bottom bar are hidden (the app
/// takes the whole screen; a swipe from the edge shows them for a moment),
/// and take the app's own colour when they do show. Sent when the colour
/// changes (themes) and every few seconds, to hide them again if they came back.
#[component]
pub fn SystemBars() -> Element {
    use_hook(|| {
        spawn(async move {
            let mut watch = document::eval(TOP_COLOUR_JS);
            let mut last = None;
            let mut ticks = 0u32;
            while let Ok(css) = watch.recv::<String>().await {
                ticks += 1;
                let Some(rgb) = parse_css_rgb(&css) else { continue };
                if last == Some(rgb) && ticks % 3 != 0 {
                    continue;
                }
                last = Some(rgb);
                let argb = (0xFF00_0000u32 | (rgb.0 as u32) << 16 | (rgb.1 as u32) << 8 | rgb.2 as u32) as i32;
                platform::set_bars(argb, wants_light_icons(rgb));
            }
        });
    });
    rsx! {}
}

// ---------- the Stream browser (step 3) ----------

/// Open the real browser over the top `percent` of the screen at `url`.
pub fn browser_open(url: &str, percent: i32, hint: &str) -> Result<(), String> {
    platform::browser_open(url, percent, hint)
}

/// The sound of the video playing in it since last time: 16 kHz mono.
pub fn browser_take_audio() -> Option<Vec<i16>> {
    platform::browser_take_audio()
}

/// "url:…", "title:…", "status:…", "time:cur,dur,playing" or "close".
pub fn browser_event() -> Option<String> {
    platform::browser_event()
}

/// Run a short script in the page.
pub fn browser_eval(js: &str) {
    platform::browser_eval(js)
}

pub fn browser_close() {
    platform::browser_close()
}

// ---------- Android's own video player (step 4) ----------

/// Play your own file (MKV too) in Android's player over the top `percent`
/// of the screen, starting at `start_ms`.
pub fn video_open(path: &str, percent: i32, start_ms: i32) -> Result<(), String> {
    platform::video_open(path, percent, start_ms)
}

/// Where the video is: (position ms, length ms, playing).
pub fn video_state() -> Option<(u32, u32, bool)> {
    let s = platform::video_state()?;
    let mut parts = s.split(',');
    let pos = parts.next()?.trim().parse::<i64>().ok()?.max(0) as u32;
    let len = parts.next()?.trim().parse::<i64>().ok()?.max(0) as u32;
    let playing = parts.next()?.trim() == "1";
    Some((pos, len, playing))
}

/// "ended", "error:what,extra", "full:1" or "full:0".
pub fn video_event() -> Option<String> {
    platform::video_event()
}

pub fn video_play() {
    platform::video_play()
}

pub fn video_pause() {
    platform::video_pause()
}

pub fn video_seek(ms: i32) {
    platform::video_seek(ms)
}

/// The subtitle line drawn on the picture ("" for none).
pub fn video_subtitle(text: &str) {
    platform::video_subtitle(text)
}

/// Leave full screen (to show the watch-time panel).
pub fn video_leave_full() {
    platform::video_leave_full()
}

pub fn video_close() {
    platform::video_close()
}

/// The next button pressed on the lock screen, notification, earbuds, car
/// or watch: "play", "pause", "next", "prev", "stop", "seek:<ms>".
pub fn next_command() -> Option<String> {
    platform::next_command()
}

#[cfg(target_os = "android")]
mod platform {
    use std::sync::OnceLock;

    use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
    use jni::{JNIEnv, JavaVM};

    /// ItalianBridge's and ItalianBrowser's classes, each found once through
    /// the app's class loader.
    static BRIDGE: OnceLock<Option<GlobalRef>> = OnceLock::new();
    static BROWSER: OnceLock<Option<GlobalRef>> = OnceLock::new();
    static VIDEO: OnceLock<Option<GlobalRef>> = OnceLock::new();

    /// The same for Android's own video player (ItalianVideo).
    fn with_video<T>(f: impl FnOnce(&mut JNIEnv, &JObject, &JClass) -> jni::errors::Result<T>) -> Option<T> {
        with_class(&VIDEO, "dev.dioxus.main.ItalianVideo", f)
    }

    /// A no-argument call on ItalianVideo.
    fn video_call(name: &str) {
        let _ = with_video(|env, _, class| {
            env.call_static_method(class, name, "()V", &[])?;
            Ok(())
        });
    }

    /// A call on ItalianVideo that takes only the app context.
    fn video_call_ctx(name: &str) {
        let _ = with_video(|env, ctx, class| {
            env.call_static_method(class, name, "(Landroid/content/Context;)V", &[JValue::Object(ctx)])?;
            Ok(())
        });
    }

    fn string_from(env: &mut JNIEnv, v: JObject) -> jni::errors::Result<Option<String>> {
        if v.is_null() {
            return Ok(None);
        }
        Ok(Some(env.get_string(&JString::from(v))?.into()))
    }

    pub fn video_open(path: &str, percent: i32, start_ms: i32) -> Result<(), String> {
        let answer = with_video(|env, ctx, class| {
            let p = env.new_string(path)?;
            let v = env
                .call_static_method(
                    class,
                    "open",
                    "(Landroid/content/Context;Ljava/lang/String;II)Ljava/lang/String;",
                    &[JValue::Object(ctx), JValue::Object(&p), JValue::Int(percent), JValue::Int(start_ms)],
                )?
                .l()?;
            string_from(env, v)
        })
        .flatten();
        match answer {
            Some(s) if s == "ok" => Ok(()),
            Some(s) => Err(s),
            None => Err("Android's video player part is missing: is the new MainActivity.kt in the android folder?".into()),
        }
    }

    pub fn video_state() -> Option<String> {
        with_video(|env, _, class| {
            let v = env.call_static_method(class, "state", "()Ljava/lang/String;", &[])?.l()?;
            string_from(env, v)
        })
        .flatten()
    }

    pub fn video_event() -> Option<String> {
        with_video(|env, _, class| {
            let v = env.call_static_method(class, "nextEvent", "()Ljava/lang/String;", &[])?.l()?;
            string_from(env, v)
        })
        .flatten()
    }

    pub fn video_play() {
        video_call("play")
    }

    pub fn video_pause() {
        video_call("pause")
    }

    pub fn video_seek(ms: i32) {
        let _ = with_video(|env, _, class| {
            env.call_static_method(class, "seek", "(I)V", &[JValue::Int(ms)])?;
            Ok(())
        });
    }

    pub fn video_subtitle(text: &str) {
        let _ = with_video(|env, _, class| {
            let t = env.new_string(text)?;
            env.call_static_method(class, "subtitle", "(Ljava/lang/String;)V", &[JValue::Object(&t)])?;
            Ok(())
        });
    }

    pub fn video_leave_full() {
        video_call_ctx("leaveFull")
    }

    pub fn video_close() {
        video_call_ctx("closeVideo")
    }

    /// Run `f` with the env, the app context and the bridge class.
    fn with_bridge<T>(f: impl FnOnce(&mut JNIEnv, &JObject, &JClass) -> jni::errors::Result<T>) -> Option<T> {
        with_class(&BRIDGE, "dev.dioxus.main.ItalianBridge", f)
    }

    /// The same for the Stream browser (ItalianBrowser).
    fn with_browser<T>(f: impl FnOnce(&mut JNIEnv, &JObject, &JClass) -> jni::errors::Result<T>) -> Option<T> {
        with_class(&BROWSER, "dev.dioxus.main.ItalianBrowser", f)
    }

    fn with_class<T>(
        cell: &'static OnceLock<Option<GlobalRef>>,
        class_name: &str,
        f: impl FnOnce(&mut JNIEnv, &JObject, &JClass) -> jni::errors::Result<T>,
    ) -> Option<T> {
        let ctx = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let context = unsafe { JObject::from_raw(ctx.context().cast()) };
        let class = cell
            .get_or_init(|| {
                let found = (|| -> jni::errors::Result<GlobalRef> {
                    let loader = env.call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
                    let name = env.new_string(class_name)?;
                    let class = env
                        .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
                        .l()?;
                    env.new_global_ref(class)
                })();
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_clear();
                }
                found.ok()
            })
            .as_ref()?;
        let class = JClass::from(unsafe { JObject::from_raw(class.as_obj().as_raw()) });
        let out = f(&mut env, &context, &class);
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
            return None;
        }
        out.ok()
    }

    pub fn music_update(title: &str, artist: &str, duration_ms: i64, position_ms: i64, playing: bool, has_next: bool) -> bool {
        with_bridge(|env, ctx, class| {
            let t = env.new_string(title)?;
            let a = env.new_string(artist)?;
            env.call_static_method(
                class,
                "musicUpdate",
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;JJZZ)V",
                &[
                    JValue::Object(ctx),
                    JValue::Object(&t),
                    JValue::Object(&a),
                    JValue::Long(duration_ms),
                    JValue::Long(position_ms),
                    JValue::Bool(playing as u8),
                    JValue::Bool(has_next as u8),
                ],
            )?;
            Ok(())
        })
        .is_some()
    }

    pub fn music_stop() {
        let _ = with_bridge(|env, ctx, class| {
            env.call_static_method(class, "musicStop", "(Landroid/content/Context;)V", &[JValue::Object(ctx)])?;
            Ok(())
        });
    }

    pub fn request_focus() -> bool {
        with_bridge(|env, ctx, class| env.call_static_method(class, "requestFocus", "(Landroid/content/Context;)Z", &[JValue::Object(ctx)])?.z())
            .unwrap_or(false)
    }

    pub fn set_bars(argb: i32, light_icons: bool) {
        let _ = with_bridge(|env, ctx, class| {
            env.call_static_method(
                class,
                "setBars",
                "(Landroid/content/Context;IZ)V",
                &[JValue::Object(ctx), JValue::Int(argb), JValue::Bool(light_icons as u8)],
            )?;
            Ok(())
        });
    }

    // ---------- the Stream browser ----------

    pub fn browser_open(url: &str, percent: i32, hint: &str) -> Result<(), String> {
        let answer = with_browser(|env, ctx, class| {
            let u = env.new_string(url)?;
            let h = env.new_string(hint)?;
            let v = env
                .call_static_method(
                    class,
                    "open",
                    "(Landroid/content/Context;Ljava/lang/String;ILjava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(ctx), JValue::Object(&u), JValue::Int(percent), JValue::Object(&h)],
                )?
                .l()?;
            let s: String = env.get_string(&JString::from(v))?.into();
            Ok(s)
        });
        match answer {
            Some(s) if s == "ok" => Ok(()),
            Some(s) => Err(s),
            None => Err("The browser part of the app is missing: is the new MainActivity.kt in the android folder?".into()),
        }
    }

    pub fn browser_take_audio() -> Option<Vec<i16>> {
        with_browser(|env, _, class| {
            let v = env.call_static_method(class, "takeAudio", "()[S", &[])?.l()?;
            if v.is_null() {
                return Ok(None);
            }
            let arr = jni::objects::JShortArray::from(v);
            let n = env.get_array_length(&arr)? as usize;
            let mut out = vec![0i16; n];
            env.get_short_array_region(&arr, 0, &mut out)?;
            Ok(Some(out))
        })
        .flatten()
    }

    pub fn browser_event() -> Option<String> {
        with_browser(|env, _, class| {
            let v = env.call_static_method(class, "nextEvent", "()Ljava/lang/String;", &[])?.l()?;
            if v.is_null() {
                return Ok(None);
            }
            let s: String = env.get_string(&JString::from(v))?.into();
            Ok(Some(s))
        })
        .flatten()
    }

    pub fn browser_eval(js: &str) {
        let _ = with_browser(|env, _, class| {
            let j = env.new_string(js)?;
            env.call_static_method(class, "eval", "(Ljava/lang/String;)V", &[JValue::Object(&j)])?;
            Ok(())
        });
    }

    pub fn browser_close() {
        let _ = with_browser(|env, ctx, class| {
            env.call_static_method(class, "close", "(Landroid/content/Context;)V", &[JValue::Object(ctx)])?;
            Ok(())
        });
    }

    pub fn next_command() -> Option<String> {
        with_bridge(|env, _, class| {
            let v = env.call_static_method(class, "nextCommand", "()Ljava/lang/String;", &[])?.l()?;
            if v.is_null() {
                return Ok(None);
            }
            let s: String = env.get_string(&JString::from(v))?.into();
            Ok(Some(s))
        })
        .flatten()
    }

    pub fn ping() -> Result<String, String> {
        let ctx = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
        let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
        let context = unsafe { JObject::from_raw(ctx.context().cast()) };
        let out = (|| -> jni::errors::Result<String> {
            let loader = env.call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
            let name = env.new_string("dev.dioxus.main.ItalianBridge")?;
            let class = env
                .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
                .l()?;
            let class = JClass::from(class);
            let hello = env.call_static_method(&class, "ping", "()Ljava/lang/String;", &[])?.l()?;
            let hello: String = env.get_string(&JString::from(hello))?.into();
            Ok(hello)
        })();
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
            return Err("the Kotlin code isn't in this build (ItalianBridge not found)".into());
        }
        out.map_err(|e| e.to_string())
    }
}

#[cfg(not(target_os = "android"))]
mod platform {
    pub fn ping() -> Result<String, String> {
        Err("only on Android".into())
    }
    pub fn music_update(_t: &str, _a: &str, _d: i64, _p: i64, _playing: bool, _next: bool) -> bool {
        false
    }
    pub fn music_stop() {}
    pub fn request_focus() -> bool {
        false
    }
    pub fn next_command() -> Option<String> {
        None
    }
    pub fn browser_open(_url: &str, _percent: i32, _hint: &str) -> Result<(), String> {
        Err("only on Android".into())
    }
    pub fn browser_take_audio() -> Option<Vec<i16>> {
        None
    }
    pub fn browser_event() -> Option<String> {
        None
    }
    pub fn browser_eval(_js: &str) {}
    pub fn browser_close() {}
    pub fn set_bars(_argb: i32, _light_icons: bool) {}
    pub fn video_open(_path: &str, _percent: i32, _start_ms: i32) -> Result<(), String> {
        Err("only on Android".into())
    }
    pub fn video_state() -> Option<String> {
        None
    }
    pub fn video_event() -> Option<String> {
        None
    }
    pub fn video_play() {}
    pub fn video_pause() {}
    pub fn video_seek(_ms: i32) {}
    pub fn video_subtitle(_text: &str) {}
    pub fn video_leave_full() {}
    pub fn video_close() {}
}

/// A row in Settings: the bridge test's result.
#[component]
pub fn BridgeCheck() -> Element {
    let theme = use_theme();
    let result = use_hook(ping);
    let (ok, line) = match result {
        Ok(hello) => (true, hello),
        Err(e) => (false, e),
    };
    let dot = if ok { "size-2.5 rounded-full bg-green-400" } else { "size-2.5 rounded-full bg-red-400" };
    rsx! {
        div { class: "flex items-center gap-2 text-xs",
            span { class: dot }
            span { class: theme.muted(), {theme.t("Android bridge:")} }
            span { class: "font-mono break-all", "{line}" }
        }
    }
}

#[cfg(test)]
mod bar_tests {
    use super::*;

    #[test]
    fn reads_page_colours() {
        assert_eq!(parse_css_rgb("rgb(15, 23, 42)"), Some((15, 23, 42)));
        assert_eq!(parse_css_rgb("rgba(255, 255, 255, 1)"), Some((255, 255, 255)));
        assert_eq!(parse_css_rgb("rgba(0, 0, 0, 0)"), None);
        assert!(wants_light_icons((15, 23, 42)));
        assert!(!wants_light_icons((250, 250, 250)));
    }
}
