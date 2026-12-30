//! Sounds and vibration for the app's moments: a right or wrong answer, coins
//! coming in, a loot box opening, a level up, a shelf tier turning gold.
//! The kit: taps and pips, coin tings (alone or as a cascade), swishes,
//! smashes, bangs, rising level-up sweeps, fanfares, and the big Epic.
//! `sequence` plays several one after another, like a game's results screen.
//!
//! The sounds are made by the app itself (short synthesized tones), so there
//! are no sound files to license or ship. Vibration uses Android's vibrator
//! (needs android.permission.VIBRATE in Dioxus.toml). Both can be switched off
//! in Settings (meta keys `sounds_off`, `vibration_off`).

use std::f32::consts::TAU;

const RATE: u32 = 44_100;
const VOLUME: f32 = 0.5;
/// Loudness push before the soft limiter: big moments hit hard without crackling.
const DRIVE: f32 = 1.8;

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
    /// air moving: a card or panel sweeping in
    Swish,
    /// something breaking open: a crack with a thump under it
    Smash,
    /// a deep boom with a burst of noise: a multiplier landing
    Bang,
    /// one bright "ting" of a coin; many in a row make a cascade
    CoinDrop,
    /// a short high "pip" for XP; the number climbs the scale (0, 1, 2…)
    XpTick(u8),
    /// a rising sweep that ends in a hit and a sparkle: you went up
    LevelUp,
    /// a heavy hit: a punchy low thump with a crack on top, felt as much as heard
    Impact,
}

/// Play several cues one after another: each waits its `ms` after the one
/// before it (the first waits its `ms` from now). They're mixed into one
/// sound first (smooth, even for a fast coin cascade). Never blocks.
pub fn sequence(steps: Vec<(Cue, u64)>) {
    let (sounds, vibration) = enabled();
    if sounds {
        let mixed = mix(&steps);
        std::thread::spawn(move || {
            if let Err(e) = speaker::play(&mixed) {
                eprintln!("sfx: {e}");
            }
        });
    }
    if vibration {
        std::thread::spawn(move || {
            for (cue, ms) in steps {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                let (timings, amplitudes) = buzz(cue);
                if amplitudes.iter().any(|a| *a > 0) {
                    let _ = vibrate::pattern(&timings, &amplitudes);
                }
            }
        });
    }
}

/// Play cues at set times (milliseconds from now), in any order. Never blocks.
pub fn at(mut times: Vec<(Cue, u64)>) {
    times.sort_by_key(|(_, ms)| *ms);
    let mut last = 0u64;
    let steps = times
        .into_iter()
        .map(|(cue, ms)| {
            let gap = ms - last;
            last = ms;
            (cue, gap)
        })
        .collect();
    sequence(steps);
}

/// XP pips climbing the scale while a number counts up with an ease-out
/// over `ms`: (cue, time from the start), `count` pips, quick then slowing.
pub fn xp_ticks(ms: u64, count: u8, from_ms: u64) -> Vec<(Cue, u64)> {
    (1..=count)
        .map(|k| {
            // when the eased count passes k/count: invert 1 - (1 - t)^3
            let p = k as f32 / count as f32;
            let t = 1.0 - (1.0 - p).powf(1.0 / 3.0);
            (Cue::XpTick(k - 1), from_ms + (t * ms as f32) as u64)
        })
        .collect()
}

/// The cues of a sequence laid out on one timeline.
pub fn mix(steps: &[(Cue, u64)]) -> Vec<f32> {
    let mut out: Vec<f32> = Vec::new();
    let mut at_ms = 0u64;
    for (cue, ms) in steps {
        at_ms += ms;
        let start = (at_ms * RATE as u64 / 1000) as usize;
        let sound = render(*cue);
        if out.len() < start + sound.len() {
            out.resize(start + sound.len(), 0.0);
        }
        for (i, v) in sound.iter().enumerate() {
            out[start + i] += v;
        }
    }
    for v in out.iter_mut() {
        *v = v.tanh();
    }
    out
}

/// The coin cascade for a count-up: tings close together at first, slowing
/// down as the number settles (about `ms` long in all).
pub fn coin_cascade(ms: u64) -> Vec<(Cue, u64)> {
    let mut out = Vec::new();
    let mut t = 0u64;
    let mut gap = 45u64;
    while t < ms {
        out.push((Cue::CoinDrop, if out.is_empty() { 0 } else { gap }));
        t += gap;
        gap = (gap as f32 * 1.16) as u64 + 4;
    }
    out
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
        if !amplitudes.iter().any(|a| *a > 0) {
            return; // some sounds don't buzz
        }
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
    /// noise instead of a tone (air, cracks), through a filter that slides
    /// from `from` to `to` Hz (so a swish rises or falls)
    noise: bool,
    /// seconds to fade in (0 = a hit); swishes swell up
    attack: f32,
    /// a drop: the pitch falls fast then settles (exponential), holds its
    /// body longer, and gets harmonics so a phone speaker (which can't play
    /// deep bass) still makes you hear and feel the low end
    drop: bool,
}

fn n(freq: f32, start: f32, len: f32, gain: f32) -> Note {
    Note { from: freq, to: freq, start, len, gain, bell: true, noise: false, attack: 0.005, drop: false }
}

fn slide(from: f32, to: f32, start: f32, len: f32, gain: f32) -> Note {
    Note { from, to, start, len, gain, bell: false, noise: false, attack: 0.005, drop: false }
}

/// The drop: a deep boom whose pitch dives from `from` to `to` Hz (808 style).
fn boom(from: f32, to: f32, start: f32, len: f32, gain: f32) -> Note {
    Note { from, to, start, len, gain, bell: false, noise: false, attack: 0.0, drop: true }
}

/// Filtered noise: the filter slides from `from` to `to` Hz; `attack` seconds to swell.
fn air(from: f32, to: f32, start: f32, len: f32, gain: f32, attack: f32) -> Note {
    Note { from, to, start, len, gain, bell: false, noise: true, attack, drop: false }
}

fn notes(cue: Cue) -> Vec<Note> {
    match cue {
        Cue::Tap => vec![n(880.0, 0.0, 0.04, 0.5)],
        Cue::Correct => vec![n(659.3, 0.0, 0.12, 0.8), n(987.8, 0.08, 0.22, 0.9)],
        Cue::Wrong => vec![boom(220.0, 110.0, 0.0, 0.25, 0.8)],
        // a warm coin chime (not piercing)
        Cue::Coins => vec![
            n(1174.7, 0.0, 0.12, 0.6),
            n(1568.0, 0.07, 0.14, 0.6),
            n(1975.5, 0.14, 0.35, 0.6),
            n(2960.0, 0.2, 0.3, 0.2),
            boom(140.0, 60.0, 0.14, 0.3, 0.6),
        ],
        Cue::Reveal => vec![
            air(300.0, 2500.0, 0.0, 0.3, 0.9, 0.25),
            n(587.3, 0.0, 0.15, 0.55),
            n(740.0, 0.09, 0.15, 0.55),
            n(880.0, 0.18, 0.15, 0.55),
            boom(160.0, 42.0, 0.27, 0.7, 1.4),
            n(1174.7, 0.27, 0.7, 0.6),
            n(1480.0, 0.30, 0.6, 0.3),
            n(2349.3, 0.32, 0.5, 0.18),
        ],
        Cue::Fanfare => vec![
            n(392.0, 0.0, 0.14, 0.6),
            n(523.3, 0.12, 0.14, 0.6),
            n(659.3, 0.24, 0.14, 0.6),
            boom(150.0, 40.0, 0.36, 0.8, 1.3),
            n(784.0, 0.36, 0.8, 0.8),
            n(987.8, 0.36, 0.8, 0.5),
            n(1174.7, 0.36, 0.8, 0.35),
            n(1568.0, 0.4, 0.7, 0.2),
        ],
        // the big one: a whoosh that pulls in, a hair of silence, then the
        // drop (a huge boom) and a deep, bright chord over it
        Cue::Epic => vec![
            air(200.0, 3000.0, 0.0, 0.9, 1.4, 0.8),
            slide(110.0, 440.0, 0.1, 0.8, 0.35),
            boom(130.0, 30.0, 0.98, 1.5, 2.6),
            air(3000.0, 120.0, 0.98, 0.9, 1.6, 0.0),
            n(261.6, 1.0, 1.4, 0.6),
            n(392.0, 1.0, 1.4, 0.5),
            n(523.3, 1.05, 1.3, 0.5),
            n(659.3, 1.1, 1.2, 0.4),
            n(1046.5, 1.12, 1.1, 0.3),
            n(2093.0, 1.18, 1.0, 0.15),
        ],
        // air sweeping past: low, not hissy
        Cue::Swish => vec![air(400.0, 5000.0, 0.0, 0.32, 1.6, 0.16), air(2500.0, 500.0, 0.2, 0.18, 0.8, 0.0)],
        // a box cracking open: a body hit with a dark crack
        Cue::Smash => vec![
            boom(200.0, 45.0, 0.0, 0.45, 1.8),
            air(6500.0, 1200.0, 0.0, 0.3, 1.6, 0.0),
            air(3500.0, 500.0, 0.0, 0.4, 1.6, 0.0),
            air(900.0, 150.0, 0.03, 0.5, 1.2, 0.0),
        ],
        // a multiplier: a short pull-in, then a heavy drop that rumbles out
        Cue::Bang => vec![
            air(250.0, 2200.0, 0.0, 0.22, 1.0, 0.2),
            boom(120.0, 28.0, 0.24, 1.3, 2.5),
            air(5500.0, 800.0, 0.24, 0.25, 1.2, 0.0),
            air(2500.0, 100.0, 0.24, 0.8, 1.6, 0.0),
            n(523.3, 0.3, 0.7, 0.45),
            n(784.0, 0.34, 0.7, 0.35),
            n(1568.0, 0.36, 0.6, 0.25),
            n(2093.0, 0.4, 0.5, 0.15),
        ],
        Cue::CoinDrop => vec![n(1975.5, 0.0, 0.08, 0.5), n(2960.0, 0.01, 0.1, 0.22)],
        Cue::XpTick(k) => {
            // up the scale from a mid pip, at most an octave and a half up
            let f = 880.0 * 2f32.powf((k.min(19) as f32) / 12.0);
            vec![n(f, 0.0, 0.07, 0.65)]
        }
        // League-style level up: a rising magical sweep that pulls in,
        // a beat of silence, then the drop with a warm chord on it
        Cue::LevelUp => vec![
            air(300.0, 6500.0, 0.0, 0.8, 1.2, 0.7),
            slide(220.0, 880.0, 0.0, 0.8, 0.45),
            slide(330.0, 1320.0, 0.05, 0.75, 0.25),
            boom(120.0, 32.0, 0.88, 1.2, 2.6),
            air(2200.0, 120.0, 0.88, 0.6, 1.4, 0.0),
            n(392.0, 0.9, 0.9, 0.55),
            n(587.3, 0.9, 0.9, 0.45),
            n(784.0, 0.95, 0.9, 0.4),
            n(1568.0, 0.98, 0.8, 0.25),
            n(2349.3, 1.02, 0.7, 0.15),
        ],
        // the heavy hit: a drop with a dark crack
        Cue::Impact => vec![
            boom(150.0, 30.0, 0.0, 0.9, 2.5),
            air(6000.0, 1500.0, 0.0, 0.08, 1.3, 0.0),
            air(2500.0, 300.0, 0.0, 0.18, 1.6, 0.0),
            air(600.0, 60.0, 0.02, 0.7, 1.2, 0.0),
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
        // noise: a little random generator and a filter that follows the slide
        let mut seed: u32 = 0x9e37_79b9 ^ (first as u32);
        let (mut low, mut band) = (0.0f32, 0.0f32);
        let attack_len = (note.attack * RATE as f32).max(1.0);
        for i in 0..count {
            let t = i as f32 / count as f32;
            let freq = if note.drop {
                // dives fast, then settles: most of the fall in the first 15%
                note.to + (note.from - note.to) * (-t * 14.0).exp()
            } else {
                note.from + (note.to - note.from) * t
            };
            phase += TAU * freq / RATE as f32;
            phase2 += TAU * freq * 2.76 / RATE as f32;
            // swell in over `attack`, then fade out smoothly
            let rise = (i as f32 / attack_len).min(1.0);
            let fall_from = attack_len / count as f32;
            let curve = if note.drop { 1.1 } else { 2.2 }; // a drop keeps its body longer
            let fall = if t <= fall_from { 1.0 } else { (1.0 - (t - fall_from) / (1.0 - fall_from).max(1e-3)).max(0.0).powf(curve) };
            let env = rise * fall;
            let mut v;
            if note.noise {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let white = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
                // state-variable filter: a band around `freq`
                let f = (2.0 * (std::f32::consts::PI * freq.min(18_000.0) / RATE as f32).sin()).min(0.99);
                low += f * band;
                let high = white - low - 0.7 * band;
                band += f * high;
                v = band * 1.6;
            } else if note.drop {
                // the deep tone, driven into harmonics (2nd, 3rd) so small
                // speakers sound it; a short click at the very start is the punch
                let x = phase.sin();
                v = (x * 2.4).tanh() * 0.8 + 0.25 * (phase * 2.0).sin() + 0.12 * (phase * 3.0).sin();
                if i < (RATE as f32 * 0.004) as usize {
                    v += 0.6 * (1.0 - i as f32 / (RATE as f32 * 0.004));
                }
            } else {
                v = phase.sin();
            }
            if note.bell && !note.noise {
                v += 0.25 * phase2.sin() * (1.0 - t).powi(3);
            }
            if let Some(slot) = out.get_mut(first + i) {
                *slot += v * env * note.gain * VOLUME;
            }
        }
    }
    soft_limit(&mut out);
    out
}

/// Loud but clean: take the edge off the highs (a gentle low-pass around
/// 11 kHz: bright but not piercing), push, then round off the peaks.
fn soft_limit(samples: &mut [f32]) {
    let a = 1.0 - (-2.0 * std::f32::consts::PI * 11000.0 / RATE as f32).exp();
    let mut low = 0.0f32;
    for s in samples.iter_mut() {
        low += a * (*s - low);
        *s = (low * DRIVE).tanh() * 0.97;
    }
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
        Cue::Swish => (vec![0, 0], vec![0, 0]),
        Cue::Smash => (vec![0, 60], vec![0, 255]),
        Cue::Bang => (vec![0, 140, 60, 80], vec![0, 255, 0, 160]),
        Cue::CoinDrop => (vec![0, 0], vec![0, 0]),
        Cue::XpTick(_) => (vec![0, 8], vec![0, 60]),
        Cue::LevelUp => (vec![0, 60, 80, 60, 80, 160], vec![0, 120, 0, 180, 0, 255]),
        Cue::Impact => (vec![0, 90], vec![0, 255]),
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
        for cue in [Cue::Tap, Cue::Correct, Cue::Wrong, Cue::Coins, Cue::Reveal, Cue::Fanfare, Cue::Epic, Cue::Swish, Cue::Smash, Cue::Bang, Cue::CoinDrop, Cue::XpTick(0), Cue::XpTick(20), Cue::LevelUp, Cue::Impact] {
            let s = render(cue);
            assert!(!s.is_empty());
            assert!(s.len() < (RATE * 3) as usize, "{cue:?} is too long");
            assert!(s.iter().all(|v| v.abs() <= 1.0));
            assert!(s.iter().any(|v| v.abs() > 0.05), "{cue:?} is silent");
            let (t, a) = buzz(cue);
            assert_eq!(t.len(), a.len());
        }
    }

    #[test]
    fn cascades_and_sequences() {
        let cascade = coin_cascade(2000);
        assert!(cascade.len() > 8 && cascade.len() < 40, "{}", cascade.len());
        let total: u64 = cascade.iter().map(|(_, ms)| ms).sum();
        assert!(total <= 2300);
        let ticks = xp_ticks(1000, 12, 100);
        assert_eq!(ticks.len(), 12);
        assert!(ticks.windows(2).all(|w| w[0].1 <= w[1].1), "in order");
        assert!(ticks[0].1 >= 100 && ticks[11].1 <= 1100);
        let mixed = mix(&[(Cue::Swish, 0), (Cue::Bang, 500)]);
        assert!(mixed.len() as u32 > RATE / 2);
        assert!(mixed.iter().all(|v| v.abs() <= 1.0));
    }
}