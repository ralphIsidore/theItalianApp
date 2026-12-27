//! Downloading model files from inside the app (Settings → AI models).
//!
//! A download runs on its own thread and streams to `<file>.part`, then
//! renames it, so a half-finished file is never mistaken for a model. Progress
//! is shared through a context, so it keeps going if Settings is closed.
//!
//! - In `App`, once: `downloads::use_download_provider();`
//! - In Settings: `let dl = downloads::use_download();` then
//!   `downloads::start(dl, ModelKind::Stories, dir)`.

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
}

/// The file to download for a model, if the app knows one.
pub fn model_file(kind: ModelKind) -> Option<ModelFile> {
    match kind {
        ModelKind::Stories => Some(ModelFile {
            url: "https://huggingface.co/Qwen/Qwen3-0.6B-GGUF/resolve/main/Qwen3-0.6B-Q8_0.gguf",
            file: "model.gguf",
            size_label: "639 MB",
            source: "Qwen3 0.6B · Apache 2.0",
        }),
        _ => None,
    }
}

/// Is the model's file already in its folder?
pub fn is_downloaded(kind: ModelKind, dir: &Path) -> bool {
    model_file(kind).map(|f| dir.join(f.file).is_file()).unwrap_or(false)
}

#[derive(Clone, PartialEq, Debug)]
pub enum DownloadState {
    Idle,
    Running { kind: ModelKind, done: u64, total: Option<u64> },
    Done(ModelKind),
    Failed(ModelKind, String),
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

/// Start downloading `kind`'s file into `dir`. Does nothing if one is running.
pub fn start(mut state: Signal<DownloadState>, kind: ModelKind, dir: PathBuf) {
    if matches!(*state.peek(), DownloadState::Running { .. }) {
        return;
    }
    let Some(file) = model_file(kind) else { return };
    state.set(DownloadState::Running { kind, done: 0, total: None });

    let (tx, mut rx) = futures_channel::mpsc::unbounded::<DownloadState>();
    std::thread::Builder::new()
        .name("model-download".into())
        .spawn(move || {
            let send = |s: DownloadState| {
                let _ = tx.unbounded_send(s);
            };
            match fetch(file.url, &dir, file.file, |done, total| send(DownloadState::Running { kind, done, total })) {
                Ok(()) => send(DownloadState::Done(kind)),
                Err(e) => send(DownloadState::Failed(kind, e)),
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
    fn labels() {
        assert_eq!(progress_label(312_000_000, Some(639_000_000)), "312 / 639 MB");
        assert_eq!(progress_label(5_000_000, None), "5 MB");
    }

    #[test]
    fn fraction_only_with_a_size() {
        let s = DownloadState::Running { kind: ModelKind::Stories, done: 50, total: Some(100) };
        assert_eq!(s.fraction(), Some(0.5));
        let s = DownloadState::Running { kind: ModelKind::Stories, done: 50, total: None };
        assert_eq!(s.fraction(), None);
    }
}
