//! The microphone permission: is it on, ask Android for it, or open this
//! app's page in the phone's Settings so the learner can switch it on.
//!
//! Android needs `android.permission.RECORD_AUDIO` in the app's manifest
//! (Dioxus.toml `[permissions] microphone`) or none of this can turn it on.
//! On a computer the system asks by itself, so the microphone counts as on.

use rusqlite::params;

use crate::store;

/// Has the learner already seen the first-launch microphone screen?
pub fn mic_prompt_seen() -> bool {
    store::read(|c| {
        c.query_row("SELECT value FROM meta WHERE key = 'mic_prompt_seen'", [], |r| r.get::<_, String>(0))
    })
    .is_some_and(|v| v == "1")
}

/// Don't show the first-launch microphone screen again.
pub fn mark_mic_prompt_seen() {
    store::write(|tx| {
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('mic_prompt_seen', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params!["1"],
        )
    });
}

/// Is the microphone allowed for this app?
pub fn mic_allowed() -> bool {
    platform::mic_allowed()
}

/// Show Android's own "Allow microphone?" dialog. Android stops showing it
/// after the learner says no twice; then only Settings can turn it on.
pub fn ask_for_mic() -> Result<(), String> {
    platform::ask_for_mic()
}

/// Open this app's page in the phone's Settings (Permissions is one tap away).
pub fn open_app_settings() -> Result<(), String> {
    platform::open_app_settings()
}

#[cfg(target_os = "android")]
mod platform {
    use jni::objects::{JObject, JValue};
    use jni::{JNIEnv, JavaVM};

    const RECORD_AUDIO: &str = "android.permission.RECORD_AUDIO";
    /// Any number: we read the answer by checking again, not from the callback.
    const REQUEST_CODE: i32 = 4711;
    const FLAG_ACTIVITY_NEW_TASK: i32 = 0x1000_0000;

    /// Run `f` with the JNI env and the app's activity. A Java exception is
    /// cleared and turned into an error, so later calls still work.
    fn with_activity<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> Result<T, String> {
        let ctx = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
        let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
        let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
        let out = f(&mut env, &activity);
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        out.map_err(|e| e.to_string())
    }

    pub fn mic_allowed() -> bool {
        with_activity(|env, activity| {
            let name = env.new_string(RECORD_AUDIO)?;
            // context.checkSelfPermission(name) == PERMISSION_GRANTED (0)
            let result = env
                .call_method(activity, "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(&name)])?
                .i()?;
            Ok(result == 0)
        })
        .unwrap_or(false)
    }

    pub fn ask_for_mic() -> Result<(), String> {
        with_activity(|env, activity| {
            let name = env.new_string(RECORD_AUDIO)?;
            let list = env.new_object_array(1, "java/lang/String", &name)?;
            // activity.requestPermissions(new String[]{RECORD_AUDIO}, code)
            env.call_method(
                activity,
                "requestPermissions",
                "([Ljava/lang/String;I)V",
                &[JValue::Object(&list), JValue::Int(REQUEST_CODE)],
            )?;
            Ok(())
        })
    }

    pub fn open_app_settings() -> Result<(), String> {
        with_activity(|env, activity| {
            // new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS)
            let action = env.new_string("android.settings.APPLICATION_DETAILS_SETTINGS")?;
            let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[JValue::Object(&action)])?;
            // Uri.fromParts("package", context.getPackageName(), null)
            let package = env.call_method(activity, "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
            let scheme = env.new_string("package")?;
            let uri = env
                .call_static_method(
                    "android/net/Uri",
                    "fromParts",
                    "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Landroid/net/Uri;",
                    &[JValue::Object(&scheme), JValue::Object(&package), JValue::Object(&JObject::null())],
                )?
                .l()?;
            env.call_method(&intent, "setData", "(Landroid/net/Uri;)Landroid/content/Intent;", &[JValue::Object(&uri)])?;
            env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(FLAG_ACTIVITY_NEW_TASK)])?;
            env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
            Ok(())
        })
    }
}

#[cfg(not(target_os = "android"))]
mod platform {
    pub fn mic_allowed() -> bool {
        true
    }
    pub fn ask_for_mic() -> Result<(), String> {
        Ok(())
    }
    pub fn open_app_settings() -> Result<(), String> {
        Ok(())
    }
}
