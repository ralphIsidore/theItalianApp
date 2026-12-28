//! Saying Italian out loud with the phone's own voice.
//!
//! Android's WebView can't speak (it has no speechSynthesis), so this talks to
//! Android's built-in TextToSpeech through JNI. It uses the phone's Italian voice
//! (Google's, on most phones): free, works offline once the voice is installed,
//! and covers every word, phrase and story.
//!
//! On a Mac while developing it uses `say` with an Italian voice; elsewhere it's silent.
//!
//! Call `speech::say("la casa")` from a click handler. Never blocks the screen.

/// How a narrator voice from the Market sounds: (pitch, speed), 1.0 = normal.
pub fn voice_style(key: &str) -> (f32, f32) {
    match key {
        // Nonna: lower and slower
        "voice-nonna" => (0.8, 0.85),
        // Giovane: brighter and a little quicker
        "voice-giovane" => (1.25, 1.1),
        // Narratore, the free default
        _ => (1.0, 1.0),
    }
}

/// Stop speaking now (the "Stop" on Listen in the book reader).
pub fn stop() {
    crate::narrator::stop();
    std::thread::spawn(|| {
        if let Err(e) = platform::stop() {
            eprintln!("speech: {e}");
        }
    });
}

/// Speak `text` in Italian, in the narrator voice in use (a natural voice
/// from narrator.rs if one is chosen and downloaded). A new call interrupts
/// the one before.
pub fn say(text: &str) {
    let text = text.trim().to_string();
    if text.is_empty() {
        return;
    }
    let voice = crate::store::read(|c| Ok(crate::screens::market::data::active(c, "voice"))).unwrap_or_default();
    // a natural voice from the Market (Sara, Nicola): its own model, once
    // downloaded; until then (or if it fails) the phone's voice speaks
    if crate::narrator::is_natural(&voice) {
        if crate::narrator::is_ready(&voice) {
            crate::narrator::stop();
            let key = voice.clone();
            std::thread::spawn(move || {
                if let Err(e) = crate::narrator::say(&key, &text, 1.0) {
                    eprintln!("narrator: {e}");
                    let _ = platform::say(&text, 1.0, 1.0);
                }
            });
            return;
        }
        crate::narrator::prepare(&voice);
    }
    let (pitch, speed) = voice_style(&voice);
    std::thread::spawn(move || {
        if let Err(e) = platform::say(&text, pitch, speed) {
            eprintln!("speech: {e}");
        }
    });
}

#[cfg(target_os = "android")]
mod platform {
    use std::sync::{Mutex, OnceLock};

    use jni::objects::{GlobalRef, JObject, JValue};
    use jni::JavaVM;

    /// One TextToSpeech for the whole app, made on first use.
    static TTS: OnceLock<Mutex<Option<GlobalRef>>> = OnceLock::new();

    /// tts.stop(), if the voice has been started.
    pub fn stop() -> Result<(), String> {
        let Some(slot) = TTS.get() else { return Ok(()) };
        let guard = slot.lock().map_err(|_| "speech is busy".to_string())?;
        let Some(tts) = guard.as_ref() else { return Ok(()) };
        let ctx = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
        let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
        env.call_method(tts.as_obj(), "stop", "()I", &[]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn say(text: &str, pitch: f32, speed: f32) -> Result<(), String> {
        let ctx = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
        let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
        let context = unsafe { JObject::from_raw(ctx.context().cast()) };

        let slot = TTS.get_or_init(|| Mutex::new(None));
        let mut guard = slot.lock().map_err(|_| "speech is busy".to_string())?;
        if guard.is_none() {
            // new TextToSpeech(context, null): it starts up in the background
            let tts = env
                .new_object(
                    "android/speech/tts/TextToSpeech",
                    "(Landroid/content/Context;Landroid/speech/tts/TextToSpeech$OnInitListener;)V",
                    &[JValue::Object(&context), JValue::Object(&JObject::null())],
                )
                .map_err(|e| format!("couldn't start text to speech: {e}"))?;
            *guard = Some(env.new_global_ref(tts).map_err(|e| e.to_string())?);
            // the voice needs a moment to start the first time
            drop(guard);
            std::thread::sleep(std::time::Duration::from_millis(700));
            guard = slot.lock().map_err(|_| "speech is busy".to_string())?;
        }
        let Some(tts) = guard.as_ref() else { return Err("text to speech isn't ready".into()) };

        // tts.setLanguage(Locale.ITALIAN)
        let italian = env
            .get_static_field("java/util/Locale", "ITALIAN", "Ljava/util/Locale;")
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        env.call_method(tts.as_obj(), "setLanguage", "(Ljava/util/Locale;)I", &[JValue::Object(&italian)])
            .map_err(|e| format!("no Italian voice: {e}"))?;
        // the narrator voice in use: tts.setPitch(p), tts.setSpeechRate(s)
        env.call_method(tts.as_obj(), "setPitch", "(F)I", &[JValue::Float(pitch)]).map_err(|e| e.to_string())?;
        env.call_method(tts.as_obj(), "setSpeechRate", "(F)I", &[JValue::Float(speed)]).map_err(|e| e.to_string())?;

        // tts.speak(text, QUEUE_FLUSH, null, "word")
        let jtext = env.new_string(text).map_err(|e| e.to_string())?;
        let id = env.new_string("word").map_err(|e| e.to_string())?;
        env.call_method(
            tts.as_obj(),
            "speak",
            "(Ljava/lang/CharSequence;ILandroid/os/Bundle;Ljava/lang/String;)I",
            &[JValue::Object(&jtext), JValue::Int(0), JValue::Object(&JObject::null()), JValue::Object(&id)],
        )
        .map_err(|e| format!("couldn't speak: {e}"))?;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    /// `say` with Alice, the Italian voice macOS ships with (speed only:
    /// `say` can't change pitch).
    pub fn say(text: &str, _pitch: f32, speed: f32) -> Result<(), String> {
        let words_per_minute = ((175.0 * speed).round() as u32).to_string();
        std::process::Command::new("say")
            .args(["-v", "Alice", "-r", &words_per_minute, text])
            .status()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn stop() -> Result<(), String> {
        std::process::Command::new("killall").arg("say").status().map(|_| ()).map_err(|e| e.to_string())
    }
}

#[cfg(not(any(target_os = "android", target_os = "macos")))]
mod platform {
    pub fn say(_text: &str, _pitch: f32, _speed: f32) -> Result<(), String> {
        Ok(())
    }
    pub fn stop() -> Result<(), String> {
        Ok(())
    }
}
