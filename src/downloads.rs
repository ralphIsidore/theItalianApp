//! Downloading model files from inside the app (Settings → AI models).
//!
//! A download runs on its own thread and streams to `<file>.part`, then
//! renames it, so a half-finished file is never mistaken for a model. Progress
//! is shared through a context, so it keeps going if Settings is closed.
//!
//! - In `App`, once: `downloads::use_download_provider();`
//! - In Settings: `let dl = downloads::use_download();` then
//!   `downloads::start(dl, ModelKind::Stories, model_id, dir)`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use dioxus::prelude::*;
use futures_util::StreamExt;

use crate::state::ModelKind;

/// A file a model needs, and where to get it.
pub struct ModelFile {
    pub url: &'static str,
    /// the name the model loader looks for
    pub file: &'static str,
    /// shown before downloading
    pub size_label: &'static str,
    /// shown as the source
    pub source: &'static str,
    /// shown on the model's chip in Settings
    pub label: &'static str,
    /// small files the model also needs, fetched after the main one: (url, name)
    pub extra: &'static [(&'static str, &'static str)],
}

/// The file to download for a model choice (`model_id` from Settings), if
/// the app knows one. Each choice has its own folder (`model_dir(model_id)`).
pub fn model_file(kind: ModelKind, model_id: &str) -> Option<ModelFile> {
    match (kind, model_id) {
        // small and quick, but its Italian is shaky
        (ModelKind::Stories, "llm-1b") => Some(ModelFile {
            url: "https://huggingface.co/Qwen/Qwen3-0.6B-GGUF/resolve/main/Qwen3-0.6B-Q8_0.gguf",
            file: "model.gguf",
            size_label: "639 MB",
            source: "Qwen3 0.6B · Apache 2.0",
            label: "Qwen3 0.6B · 639 MB",
            extra: &[],
        }),
        // better than 0.6B, still weak Italian
        (ModelKind::Stories, "llm-3b") => Some(ModelFile {
            url: "https://huggingface.co/unsloth/Qwen3-1.7B-GGUF/resolve/main/Qwen3-1.7B-Q4_K_M.gguf",
            file: "model.gguf",
            size_label: "1.1 GB",
            source: "Qwen3 1.7B (Q4_K_M) · Apache 2.0",
            label: "Qwen3 1.7B · 1.1 GB",
            extra: &[],
        }),
        // Google's phone-sized model, the best Italian of the three; a big file
        (ModelKind::Stories, GEMMA_E2B) => Some(ModelFile {
            url: "https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF/resolve/main/gemma-4-E2B-it-Q4_K_M.gguf",
            file: "model.gguf",
            size_label: "3.1 GB",
            source: "Gemma 4 E2B (Q4_K_M) · Apache 2.0",
            label: "Gemma 4 E2B · 3.1 GB",
            extra: &[],
        }),
        // hears the sounds you make (IPA), in many languages; scores speaking practice
        (ModelKind::Pronunciation, "phoneme-small") => Some(ModelFile {
            url: "https://huggingface.co/KraZho/wav2vec2-xlsr-53-espeak-cv-ft-ONNX-int8/resolve/main/onnx/model_quantized.onnx",
            file: "model.onnx",
            size_label: "355 MB",
            source: "wav2vec2 XLSR-53 phonemes (int8) · Apache 2.0",
            label: "XLSR-53 · 355 MB",
            extra: &[(
                "https://huggingface.co/KraZho/wav2vec2-xlsr-53-espeak-cv-ft-ONNX-int8/resolve/main/vocab.json",
                "vocab.json",
            )],
        }),
        // the same model unshrunk: a little more exact, much bigger
        (ModelKind::Pronunciation, "phoneme-large") => Some(ModelFile {
            url: "https://huggingface.co/OpenVoiceOS-Model-Exports/wav2vec2-xlsr-53-espeak-cv-ft-onnx/resolve/main/wav2vec2_xlsr53_espeak_cv_ft.onnx",
            file: "model.onnx",
            size_label: "1.26 GB",
            source: "wav2vec2 XLSR-53 phonemes (full) · Apache 2.0",
            label: "XLSR-53 full · 1.26 GB",
            extra: &[(
                "https://huggingface.co/OpenVoiceOS-Model-Exports/wav2vec2-xlsr-53-espeak-cv-ft-onnx/resolve/main/vocab.json",
                "vocab.json",
            )],
        }),
        // Whisper: writes down songs and videos that have no lyrics or subtitles
        (ModelKind::Transcription, "whisper-base") => Some(ModelFile {
            url: "https://huggingface.co/onnx-community/whisper-base/resolve/main/onnx/decoder_model_quantized.onnx",
            file: "decoder.onnx",
            size_label: "78 MB",
            source: "OpenAI Whisper Base (int8, ONNX) · MIT",
            label: "Whisper Base · 78 MB",
            extra: &[
                ("https://huggingface.co/onnx-community/whisper-base/resolve/main/onnx/encoder_model_quantized.onnx", "encoder.onnx"),
                ("https://huggingface.co/onnx-community/whisper-base/resolve/main/vocab.json", "vocab.json"),
                ("https://huggingface.co/onnx-community/whisper-base/resolve/main/added_tokens.json", "added_tokens.json"),
            ],
        }),
        // better with fast or mumbled Italian; slower and bigger
        (ModelKind::Transcription, "whisper-small") => Some(ModelFile {
            url: "https://huggingface.co/onnx-community/whisper-small/resolve/main/onnx/decoder_model_quantized.onnx",
            file: "decoder.onnx",
            size_label: "250 MB",
            source: "OpenAI Whisper Small (int8, ONNX) · MIT",
            label: "Whisper Small · 250 MB",
            extra: &[
                ("https://huggingface.co/onnx-community/whisper-small/resolve/main/onnx/encoder_model_quantized.onnx", "encoder.onnx"),
                ("https://huggingface.co/onnx-community/whisper-small/resolve/main/vocab.json", "vocab.json"),
                ("https://huggingface.co/onnx-community/whisper-small/resolve/main/added_tokens.json", "added_tokens.json"),
            ],
        }),
        _ => None,
    }
}

/// Model id for Gemma 4 E2B (Stories). Its folder is `models/gemma-e2b`.
pub const GEMMA_E2B: &str = "gemma-e2b";

/// The choices Settings shows for a kind: `ModelKind::options()` plus models
/// the app can download that aren't in that list yet.
pub fn choices(kind: ModelKind) -> Vec<(&'static str, &'static str)> {
    let mut list = kind.options().to_vec();
    if kind == ModelKind::Stories && !list.iter().any(|(id, _)| *id == GEMMA_E2B) {
        list.push((GEMMA_E2B, "Gemma 4 E2B"));
    }
    list
}

/// Does the app know a file for any of this kind's choices?
pub fn has_files(kind: ModelKind) -> bool {
    choices(kind).iter().any(|(id, _)| model_file(kind, id).is_some())
}

/// Is the model's file already in its folder?
/// Should the app point the learner to Settings for this model? True when
/// it's turned off or its chosen file isn't on the phone yet.
pub fn needs_download(kind: ModelKind, settings: &crate::state::ModelSettings) -> bool {
    !settings.enabled
        || crate::models::model_dir(&settings.model_id)
            .map(|dir| !is_downloaded(kind, &settings.model_id, &dir))
            .unwrap_or(true)
}

pub fn is_downloaded(kind: ModelKind, model_id: &str, dir: &Path) -> bool {
    model_file(kind, model_id)
        .map(|f| dir.join(f.file).is_file() && f.extra.iter().all(|(_, name)| dir.join(name).is_file()))
        .unwrap_or(false)
}

#[derive(Clone, PartialEq, Debug)]
pub enum DownloadState {
    Idle,
    Running { kind: ModelKind, id: String, done: u64, total: Option<u64> },
    Done(ModelKind, String),
    Failed(ModelKind, String, String),
}

impl DownloadState {
    /// 0.0 to 1.0 while running, if the size is known.
    pub fn fraction(&self) -> Option<f32> {
        match self {
            DownloadState::Running { done, total: Some(t), .. } if *t > 0 => Some(*done as f32 / *t as f32),
            _ => None,
        }
    }
}

/// Call once, in `App`, next to `use_model_provider()`.
pub fn use_download_provider() -> Signal<DownloadState> {
    let state = use_signal(|| DownloadState::Idle);
    use_context_provider(|| state)
}

pub fn use_download() -> Signal<DownloadState> {
    use_context::<Signal<DownloadState>>()
}

/// Is this download about this model choice?
impl DownloadState {
    pub fn is_for(&self, kind: ModelKind, model_id: &str) -> bool {
        match self {
            DownloadState::Running { kind: k, id, .. } | DownloadState::Done(k, id) | DownloadState::Failed(k, id, _) => {
                *k == kind && id == model_id
            }
            DownloadState::Idle => false,
        }
    }
}

/// Start downloading a model choice's file into `dir`. Does nothing if one is running.
pub fn start(mut state: Signal<DownloadState>, kind: ModelKind, model_id: String, dir: PathBuf) {
    if matches!(*state.peek(), DownloadState::Running { .. }) {
        return;
    }
    let Some(file) = model_file(kind, &model_id) else { return };
    state.set(DownloadState::Running { kind, id: model_id.clone(), done: 0, total: None });

    let (tx, mut rx) = futures_channel::mpsc::unbounded::<DownloadState>();
    std::thread::Builder::new()
        .name("model-download".into())
        .spawn(move || {
            let send = |s: DownloadState| {
                let _ = tx.unbounded_send(s);
            };
            let id = model_id;
            let result = fetch(file.url, &dir, file.file, |done, total| {
                send(DownloadState::Running { kind, id: id.clone(), done, total })
            })
            // then the small extra files (vocab.json …)
            .and_then(|_| file.extra.iter().try_for_each(|(url, name)| fetch(url, &dir, name, |_, _| {})));
            match result {
                Ok(()) => send(DownloadState::Done(kind, id)),
                Err(e) => send(DownloadState::Failed(kind, id, e)),
            }
        })
        .ok();

    // only the UI side may write signals: apply updates as they arrive
    spawn(async move {
        while let Some(next) = rx.next().await {
            state.set(next);
        }
    });
}

/// Stream `url` to `dir/name.part`, then rename it to `dir/name`.
fn fetch(url: &str, dir: &Path, name: &str, mut progress: impl FnMut(u64, Option<u64>)) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    let part = dir.join(format!("{name}.part"));
    let target = dir.join(name);

    let response = ureq::get(url).call().map_err(|e| format!("download failed: {e}"))?;
    let total = response.header("Content-Length").and_then(|v| v.parse::<u64>().ok());
    let mut reader = response.into_reader();
    let mut out = std::fs::File::create(&part).map_err(|e| format!("couldn't write {}: {e}", part.display()))?;

    let mut buf = vec![0u8; 256 * 1024];
    let mut done: u64 = 0;
    let mut last_report: u64 = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| format!("couldn't write the file (is the phone full?): {e}"))?;
        done += n as u64;
        // about every 2 MB, so the screen isn't flooded
        if done - last_report >= 2 * 1024 * 1024 {
            progress(done, total);
            last_report = done;
        }
    }
    out.flush().map_err(|e| e.to_string())?;
    drop(out);
    if let Some(t) = total {
        if done != t {
            let _ = std::fs::remove_file(&part);
            return Err(format!("download incomplete ({done} of {t} bytes); try again"));
        }
    }
    std::fs::rename(&part, &target).map_err(|e| format!("couldn't finish the file: {e}"))?;
    progress(done, total);
    Ok(())
}

/// "312 / 639 MB"
pub fn progress_label(done: u64, total: Option<u64>) -> String {
    let mb = |b: u64| (b as f64 / 1_000_000.0).round() as u64;
    match total {
        Some(t) => format!("{} / {} MB", mb(done), mb(t)),
        None => format!("{} MB", mb(done)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemma_is_a_story_choice_with_a_file() {
        assert!(choices(ModelKind::Stories).iter().any(|(id, _)| *id == GEMMA_E2B));
        assert!(model_file(ModelKind::Stories, GEMMA_E2B).is_some());
        assert!(!choices(ModelKind::Transcription).iter().any(|(id, _)| *id == GEMMA_E2B));
    }

    #[test]
    fn labels() {
        assert_eq!(progress_label(312_000_000, Some(639_000_000)), "312 / 639 MB");
        assert_eq!(progress_label(5_000_000, None), "5 MB");
    }

    #[test]
    fn fraction_only_with_a_size() {
        let s = DownloadState::Running { kind: ModelKind::Stories, id: "llm-1b".into(), done: 50, total: Some(100) };
        assert_eq!(s.fraction(), Some(0.5));
        let s = DownloadState::Running { kind: ModelKind::Stories, id: "llm-1b".into(), done: 50, total: None };
        assert_eq!(s.fraction(), None);
    }
}

// ---------- opening Settings at one model ----------

/// When set, the Settings drawer opens by itself, scrolls to this model's
/// section and highlights it (and its Download button). The drawer clears it
/// when it closes. Lives here, not in the drawer's file, so any page can
/// reach it as `crate::downloads::open_settings_at`.
pub static SETTINGS_FOCUS: GlobalSignal<Option<ModelKind>> = Signal::global(|| None);

/// Open Settings at one model's section, ready to download: for the "Get it"
/// buttons on Speaking and Books. The drawer switches the model on too.
pub fn open_settings_at(kind: ModelKind) {
    *SETTINGS_FOCUS.write() = Some(kind);
}
