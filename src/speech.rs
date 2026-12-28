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

/// Speak `text` in Italian. A new call interrupts the one before.
pub fn say(text: &str) {
    let text = text.trim().to_string();
    if text.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = platform::say(&text) {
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

    pub fn say(text: &str) -> Result<(), String> {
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
    /// `say` with Alice, the Italian voice macOS ships with.
    pub fn say(text: &str) -> Result<(), String> {
        std::process::Command::new("say")
            .args(["-v", "Alice", text])
            .status()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(not(any(target_os = "android", target_os = "macos")))]
mod platform {
    pub fn say(_text: &str) -> Result<(), String> {
        Ok(())
    }
}
