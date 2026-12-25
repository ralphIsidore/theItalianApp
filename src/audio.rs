//! Microphone recording. Captures mono audio and returns it at 16 kHz,
//! which is what the speech models expect.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat, SizedSample, StreamConfig};
use std::sync::{Arc, Mutex};

pub const TARGET_RATE: u32 = 16_000;

/// Longest recording kept, in seconds. Longer audio is cut off,
/// which keeps memory and inference time small on phones.
const MAX_SECONDS: usize = 15;

/// Recording in progress. Call `finish` to stop and get the audio.
pub struct Recorder {
    stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    sample_rate: u32,
}

impl Recorder {
    pub fn start() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| "No microphone found".to_string())?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("Microphone unavailable: {e}"))?;

        let sample_rate = supported.sample_rate().0;
        let channels = supported.channels() as usize;
        let format = supported.sample_format();
        let config: StreamConfig = supported.into();

        let samples = Arc::new(Mutex::new(Vec::new()));
        let stream = match format {
            SampleFormat::F32 => build_stream::<f32>(&device, &config, channels, samples.clone()),
            SampleFormat::I16 => build_stream::<i16>(&device, &config, channels, samples.clone()),
            SampleFormat::U16 => build_stream::<u16>(&device, &config, channels, samples.clone()),
            other => Err(format!("Unsupported microphone format: {other:?}")),
        }?;
        stream.play().map_err(|e| format!("Couldn't start recording: {e}"))?;

        Ok(Self { stream, samples, sample_rate })
    }

    /// Stop recording and return 16 kHz mono audio.
    pub fn finish(self) -> Vec<f32> {
        drop(self.stream); // stops the microphone
        let raw = std::mem::take(&mut *self.samples.lock().unwrap());
        let mut audio = resample(&raw, self.sample_rate, TARGET_RATE);
        audio.truncate(MAX_SECONDS * TARGET_RATE as usize);
        audio
    }
}

/// Builds an input stream that mixes all channels down to mono f32.
fn build_stream<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    channels: usize,
    samples: Arc<Mutex<Vec<f32>>>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: cpal::FromSample<T>,
{
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let mut buf = samples.lock().unwrap();
                for frame in data.chunks(channels) {
                    let sum: f32 = frame.iter().map(|s| s.to_sample::<f32>()).sum();
                    buf.push(sum / channels as f32);
                }
            },
            |e| eprintln!("audio input error: {e}"),
            None,
        )
        .map_err(|e| format!("Couldn't open microphone: {e}"))
}

/// Simple linear resampling. Good enough for speech;
/// swap in the `rubato` crate later if quality matters.
fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let out_len = (input.len() as f64 / ratio) as usize;

    (0..out_len)
        .map(|i| {
            let pos = i as f64 * ratio;
            let idx = pos as usize;
            let frac = (pos - idx as f64) as f32;
            let a = input[idx];
            let b = *input.get(idx + 1).unwrap_or(&a);
            a + (b - a) * frac
        })
        .collect()
}