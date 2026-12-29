//! Sounds and vibration for the app's moments: a right or wrong answer, coins
//! coming in, a loot box opening, a level up, a shelf tier turning gold.
//!
//! The sounds are made by the app itself (short synthesized tones), so there
//! are no sound files to license or ship. Vibration uses Android's vibrator
//! (needs android.permission.VIBRATE in Dioxus.toml). Both can be switched off
//! in Settings (meta keys `sounds_off`, `vibration_off`).

use std::f32::consts::TAU;

const RATE: u32 = 44_100;
const VOLUME: f32 = 0.28;

/// A moment that gets a sound and a buzz.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cue {
    /// a light tap (a choice made)
    Tap,
    Correct,
    Wrong,
    /// coins counting up
    Coins,
    /// a loot box opening
    Reveal,
    /// a great round, or a level up
    Fanfare,
    /// a Vault tier turning gold: the big one
    Epic,
}

/// Play a cue's sound and vibration (each unless switched off). Never blocks.
pub fn play(cue: Cue) {
    let (sounds, vibration) = enabled();
    if sounds {
        std::thread::spawn(move || {
            if let Err(e) = speaker::play(&render(cue)) {
                eprintln!("sfx: {e}");
            }
        });
    }
    if vibration {
        let (timings, amplitudes) = buzz(cue);
        std::thread::spawn(move || {
            if let Err(e) = vibrate::pattern(&timings, &amplitudes) {
                eprintln!("vibration: {e}");
            }
        });
    }
}

/// (sounds on, vibration on), from the Settings switches.
pub fn enabled() -> (bool, bool) {
    let off = |key: &str| {
        crate::store::read(|c| c.query_row("SELECT value FROM meta WHERE key = ?1", rusqlite::params![key], |r| r.get::<_, String>(0)))
            .is_some_and(|v| v == "1")
    };
    (!off("sounds_off"), !off("vibration_off"))
}

/// Switch sounds or vibration on or off ("sounds_off" / "vibration_off").
pub fn set_off(key: &str, off: bool) {
    crate::store::write(|tx| {
        tx.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, if off { "1" } else { "0" }],
        )?;
        Ok(())
    });
}

// ---------- the sounds ----------

/// One note: frequency (Hz, or a slide from→to), start and length (seconds).
struct Note {
    from: f32,
    to: f32,
    start: f32,
    len: f32,
    gain: f32,
    /// a bell's second partial, for shine
    bell: bool,
}

fn n(freq: f32, start: f32, len: f32, gain: f32) -> Note {
    Note { from: freq, to: freq, start, len, gain, bell: true }
}

fn slide(from: f32, to: f32, start: f32, len: f32, gain: f32) -> Note {
    Note { from, to, start, len, gain, bell: false }
}

fn notes(cue: Cue) -> Vec<Note> {
    match cue {
        Cue::Tap => vec![n(1400.0, 0.0, 0.04, 0.5)],
        Cue::Correct => vec![n(1046.5, 0.0, 0.12, 0.8), n(1568.0, 0.08, 0.22, 0.9)],
        Cue::Wrong => vec![slide(240.0, 150.0, 0.0, 0.22, 0.7)],
        Cue::Coins => vec![
            n(1318.5, 0.0, 0.10, 0.6),
            n(1568.0, 0.07, 0.10, 0.6),
            n(2093.0, 0.14, 0.25, 0.7),
            n(2637.0, 0.22, 0.30, 0.4),
        ],
        Cue::Reveal => vec![
            n(784.0, 0.0, 0.15, 0.6),
            n(988.0, 0.09, 0.15, 0.6),
            n(1175.0, 0.18, 0.15, 0.6),
            n(1568.0, 0.27, 0.6, 0.8),
            n(2349.0, 0.30, 0.6, 0.3),
        ],
        Cue::Fanfare => vec![
            n(523.3, 0.0, 0.14, 0.6),
            n(659.3, 0.12, 0.14, 0.6),
            n(784.0, 0.24, 0.14, 0.6),
            n(1046.5, 0.36, 0.7, 0.9),
            n(1318.5, 0.36, 0.7, 0.5),
            n(1568.0, 0.36, 0.7, 0.4),
        ],
        // a deep impact, a rising sweep, then a bright chord
        Cue::Epic => vec![
            slide(110.0, 45.0, 0.0, 0.7, 1.0),
            slide(220.0, 1400.0, 0.35, 0.7, 0.35),
            n(523.3, 1.0, 1.2, 0.5),
            n(659.3, 1.0, 1.2, 0.45),
            n(784.0, 1.0, 1.2, 0.45),
            n(1046.5, 1.08, 1.2, 0.5),
            n(2093.0, 1.15, 1.0, 0.2),
        ],
    }
}

/// The cue as mono samples at `RATE`.
pub fn render(cue: Cue) -> Vec<f32> {
    let list = notes(cue);
    let end = list.iter().map(|x| x.start + x.len).fold(0.0f32, f32::max) + 0.05;
    let mut out = vec![0.0f32; (end * RATE as f32) as usize];
    for note in &list {
        let first = (note.start * RATE as f32) as usize;
        let count = (note.len * RATE as f32) as usize;
        let mut phase = 0.0f32;
        let mut phase2 = 0.0f32;
        for i in 0..count {
            let t = i as f32 / count as f32;
            let freq = note.from + (note.to - note.from) * t;
            phase += TAU * freq / RATE as f32;
            phase2 += TAU * freq * 2.76 / RATE as f32;
            // quick attack, smooth decay
            let attack = (i as f32 / (RATE as f32 * 0.005)).min(1.0);
            let env = attack * (1.0 - t).powf(2.2);
            let mut v = phase.sin();
            if note.bell {
                v += 0.25 * phase2.sin() * (1.0 - t).powi(3);
            }
            if let Some(slot) = out.get_mut(first + i) {
                *slot += v * env * note.gain * VOLUME;
            }
        }
    }
    for s in out.iter_mut() {
        *s = s.clamp(-1.0, 1.0);
    }
    out
}

/// The cue's vibration: (milliseconds, amplitude 0–255) pairs, off/on/off/on…
fn buzz(cue: Cue) -> (Vec<i64>, Vec<i32>) {
    match cue {
        Cue::Tap => (vec![0, 15], vec![0, 80]),
        Cue::Correct => (vec![0, 25], vec![0, 140]),
        Cue::Wrong => (vec![0, 60, 60, 60], vec![0, 120, 0, 120]),
        Cue::Coins => (vec![0, 20, 50, 20, 50, 30], vec![0, 120, 0, 150, 0, 200]),
        Cue::Reveal => (vec![0, 30, 80, 60], vec![0, 150, 0, 255]),
        Cue::Fanfare => (vec![0, 40, 60, 40, 60, 120], vec![0, 160, 0, 200, 0, 255]),
        Cue::Epic => (vec![0, 220, 120, 60, 60, 60, 60, 300], vec![0, 255, 0, 180, 0, 200, 0, 255]),
    }
}

// ---------- playing a sound ----------

mod speaker {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    /// Play mono samples at the sfx rate; returns when they end.
    pub fn play(audio: &[f32]) -> Result<(), String> {
        let device = cpal::default_host().default_output_device().ok_or("no speaker found")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        let rate = supported.sample_rate().0;
        let channels = supported.channels() as usize;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let ratio = rate as f64 / super::RATE as f64;
        let len = (audio.len() as f64 * ratio) as usize;
        let samples: Arc<Vec<f32>> = Arc::new((0..len).map(|i| audio.get((i as f64 / ratio) as usize).copied().unwrap_or(0.0)).collect());
        let pos = Arc::new(Mutex::new(0usize));
        let done = Arc::new(AtomicBool::new(false));
        macro_rules! stream_for {
            ($t:ty, $conv:expr) => {{
                let (samples, pos, done) = (samples.clone(), pos.clone(), done.clone());
                device.build_output_stream(
                    &config,
                    move |data: &mut [$t], _: &cpal::OutputCallbackInfo| {
                        let mut p = pos.lock().unwrap();
                        for frame in data.chunks_mut(channels) {
                            let s = samples.get(*p).copied().unwrap_or(0.0);
                            for out in frame.iter_mut() {
                                *out = $conv(s);
                            }
                            *p += 1;
                        }
                        if *p >= samples.len() {
                            done.store(true, Ordering::SeqCst);
                        }
                    },
                    |e| eprintln!("sfx: {e}"),
                    None,
                )
            }};
        }
        let stream = match format {
            cpal::SampleFormat::F32 => stream_for!(f32, |s: f32| s),
            cpal::SampleFormat::I16 => stream_for!(i16, |s: f32| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16),
            other => return Err(format!("unsupported speaker format: {other:?}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        while !done.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // let the last buffer finish
        std::thread::sleep(std::time::Duration::from_millis(60));
        Ok(())
    }
}

// ---------- vibrating ----------

#[cfg(target_os = "android")]
mod vibrate {
    use jni::objects::{JObject, JValue};
    use jni::JavaVM;

    /// Vibrate in a pattern: timings (ms) and amplitudes (0–255), off first.
    pub fn pattern(timings: &[i64], amplitudes: &[i32]) -> Result<(), String> {
        let ctx = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
        let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
        let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
        let result = (|| -> jni::errors::Result<()> {
            let name = env.new_string("vibrator")?;
            let vibrator = env
                .call_method(&activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&name)])?
                .l()?;
            if vibrator.is_null() {
                return Ok(());
            }
            let t = env.new_long_array(timings.len() as i32)?;
            env.set_long_array_region(&t, 0, timings)?;
            let a = env.new_int_array(amplitudes.len() as i32)?;
            env.set_int_array_region(&a, 0, amplitudes)?;
            // VibrationEffect.createWaveform(timings, amplitudes, -1): play once
            let effect = env
                .call_static_method(
                    "android/os/VibrationEffect",
                    "createWaveform",
                    "([J[II)Landroid/os/VibrationEffect;",
                    &[JValue::Object(&t), JValue::Object(&a), JValue::Int(-1)],
                )?
                .l()?;
            env.call_method(&vibrator, "vibrate", "(Landroid/os/VibrationEffect;)V", &[JValue::Object(&effect)])?;
            Ok(())
        })();
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        result.map_err(|e| e.to_string())
    }
}

#[cfg(not(target_os = "android"))]
mod vibrate {
    pub fn pattern(_timings: &[i64], _amplitudes: &[i32]) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cue_makes_a_short_clean_sound() {
        for cue in [Cue::Tap, Cue::Correct, Cue::Wrong, Cue::Coins, Cue::Reveal, Cue::Fanfare, Cue::Epic] {
            let s = render(cue);
            assert!(!s.is_empty());
            assert!(s.len() < (RATE * 3) as usize, "{cue:?} is too long");
            assert!(s.iter().all(|v| v.abs() <= 1.0));
            assert!(s.iter().any(|v| v.abs() > 0.05), "{cue:?} is silent");
            let (t, a) = buzz(cue);
            assert_eq!(t.len(), a.len());
        }
    }
}
