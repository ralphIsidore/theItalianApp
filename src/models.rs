//! Runs AI models on one background thread, one model at a time.
//!
//! Pages call `use_model(kind)`. When the page opens (or its settings change)
//! the worker thread loads that model, dropping whichever model was loaded
//! before, so only one is ever in memory. The UI never blocks: it watches
//! `ModelStatus`, and inference requests are `async` calls that the worker
//! answers when it's done.

use dioxus::prelude::*;
use futures_channel::oneshot;
use futures_util::StreamExt;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use ort::session::Session;
use ort::value::Tensor;

use crate::state::{app_data_dir, use_settings, ModelKind, ModelSettings};

#[derive(Clone, PartialEq, Debug)]
pub enum ModelStatus {
    Unloaded,
    Loading(ModelKind),
    Ready(ModelKind),
    Failed(ModelKind, String),
}

enum Command {
    Load(ModelKind, ModelSettings),
    Unload,
    /// 16 kHz mono audio in, IPA phonemes out.
    RecognizePhonemes {
        audio: Vec<f32>,
        reply: oneshot::Sender<Result<Vec<String>, String>>,
    },
    // Later: Transcribe { .. }, GenerateStory { .. }
}

/// Where a model's files live. Checked in order:
///
/// 1. `<project>/assets/models/<model_id>/`.
///    For development: this path only exists on your own computer.
/// 2. `<app data dir>/models/<model_id>/` (phones, and where downloaded
///    models will go in the shipped app). See `state::app_data_dir`.
pub fn model_dir(model_id: &str) -> Option<PathBuf> {
    let project = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("models")
        .join(model_id);
    if project.exists() {
        return Some(project);
    }
    app_data_dir().map(|d| d.join("models").join(model_id))
}

/// Handle to the worker thread. Cheap to clone.
#[derive(Clone)]
pub struct ModelManager {
    tx: mpsc::Sender<Command>,
    pub status: Signal<ModelStatus>,
}

impl ModelManager {
    pub fn load(&self, kind: ModelKind, settings: ModelSettings) {
        let _ = self.tx.send(Command::Load(kind, settings));
    }

    pub fn unload(&self) {
        let _ = self.tx.send(Command::Unload);
    }

    /// Runs the pronunciation model on 16 kHz mono audio.
    pub async fn recognize_phonemes(&self, audio: Vec<f32>) -> Result<Vec<String>, String> {
        let (reply, answer) = oneshot::channel();
        self.tx
            .send(Command::RecognizePhonemes { audio, reply })
            .map_err(|_| "model worker has stopped".to_string())?;
        answer
            .await
            .map_err(|_| "model worker dropped the request".to_string())?
    }
}

// ---------- hooks ----------

/// Call once, in `App`. Starts the worker thread and shares the manager.
pub fn use_model_provider() -> ModelManager {
    let status = use_signal(|| ModelStatus::Unloaded);

    let manager = use_hook(|| {
        let (cmd_tx, cmd_rx) = mpsc::channel::<Command>();
        let (status_tx, mut status_rx) = futures_channel::mpsc::unbounded::<ModelStatus>();

        std::thread::Builder::new()
            .name("model-worker".into())
            .spawn(move || worker(cmd_rx, status_tx))
            .expect("failed to start model worker thread");

        // Signals can only be written on the UI side, so the worker sends
        // status updates over a channel and this task applies them.
        spawn(async move {
            let mut status = status;
            while let Some(next) = status_rx.next().await {
                status.set(next);
            }
        });

        ModelManager { tx: cmd_tx, status }
    });

    use_context_provider(|| manager)
}

pub fn use_model_manager() -> ModelManager {
    use_context::<ModelManager>()
}

/// Call at the top of a page that needs a model. Loads it in the background
/// when the page opens and reloads it whenever its settings change.
///
/// The model is not unloaded when you leave the page: it stays in memory
/// until another page asks for a different one, so going back is instant.
pub fn use_model(kind: ModelKind) -> Signal<ModelStatus> {
    let settings = use_settings();
    let manager = use_model_manager();
    let status = manager.status;

    // Only changes to *this* model's settings trigger a reload,
    // not e.g. toggling dark mode.
    let config = use_memo(move || settings.read().models.get(kind).clone());

    use_effect(move || {
        let cfg = config();
        if cfg.enabled {
            manager.load(kind, cfg);
        } else {
            manager.unload();
        }
    });

    status
}

// ---------- worker thread ----------

struct Loaded {
    kind: ModelKind,
    settings: ModelSettings,
    model: Model,
}

enum Model {
    Pronunciation(PhonemeModel),
    /// Transcription and Stories aren't wired up yet.
    Placeholder,
}

fn worker(rx: mpsc::Receiver<Command>, status: futures_channel::mpsc::UnboundedSender<ModelStatus>) {
    let send = |s: ModelStatus| {
        let _ = status.unbounded_send(s);
    };
    let mut loaded: Option<Loaded> = None;

    // Ends when the app closes and the sender is dropped.
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Command::Load(kind, settings) => {
                // Already loaded with the same settings: nothing to do.
                if let Some(m) = &loaded {
                    if m.kind == kind && m.settings == settings {
                        send(ModelStatus::Ready(kind));
                        continue;
                    }
                }

                // Free the old model *before* loading the new one,
                // so two models are never in memory at once.
                loaded = None;
                send(ModelStatus::Loading(kind));

                match load_model(kind, &settings) {
                    Ok(model) => {
                        loaded = Some(Loaded { kind, settings, model });
                        send(ModelStatus::Ready(kind));
                    }
                    Err(e) => {
                        // Also shows up in the `dx serve` output / adb logcat.
                        dioxus::logger::tracing::error!("loading {kind:?} model failed: {e}");
                        send(ModelStatus::Failed(kind, e));
                    }
                }
            }

            Command::Unload => {
                loaded = None;
                send(ModelStatus::Unloaded);
            }

            Command::RecognizePhonemes { audio, reply } => {
                let result = match loaded.as_mut() {
                    Some(Loaded { model: Model::Pronunciation(m), .. }) => m.recognize(&audio),
                    _ => Err("the pronunciation model isn't loaded".to_string()),
                };
                let _ = reply.send(result);
            }
        }
    }
}

fn load_model(kind: ModelKind, settings: &ModelSettings) -> Result<Model, String> {
    let dir = model_dir(&settings.model_id)
        .ok_or_else(|| "couldn't find the app's data folder on this device".to_string())?;

    match kind {
        ModelKind::Pronunciation => {
            PhonemeModel::load(&dir, settings.threads).map(Model::Pronunciation)
        }
        // TODO: whisper-rs for Transcription, llama.cpp for Stories.
        ModelKind::Transcription | ModelKind::Stories => {
            std::thread::sleep(std::time::Duration::from_millis(800));
            Ok(Model::Placeholder)
        }
    }
}

// ---------- pronunciation: wav2vec2 phoneme recognizer ----------

/// Expects `model.onnx` and `vocab.json` in the model's folder.
/// Input: 16 kHz mono audio. Output: one IPA phoneme per entry.
struct PhonemeModel {
    session: Session,
    /// token id -> phoneme. `None` for special tokens like <pad>.
    vocab: Vec<Option<String>>,
    blank_id: usize,
}

impl PhonemeModel {
    fn load(dir: &Path, threads: usize) -> Result<Self, String> {
        let model_path = dir.join("model.onnx");
        let vocab_path = dir.join("vocab.json");

        // Create the folder from inside the app so the app owns it.
        // (Folders made by `adb shell mkdir` belong to adb, and on Android
        // the app may not be allowed to look inside them.)
        let _ = std::fs::create_dir_all(dir);

        // Use metadata() rather than exists(): exists() says "false" for a
        // permission error too, which hides the real problem.
        if let Err(e) = std::fs::metadata(&model_path) {
            return Err(match e.kind() {
                std::io::ErrorKind::NotFound => format!("missing {}", model_path.display()),
                _ => format!("can't access {}: {e}", model_path.display()),
            });
        }

        let session = build_session(&model_path, threads)
            .map_err(|e| format!("couldn't load model.onnx: {e}"))?;

        // vocab.json maps phoneme -> id, e.g. {"<pad>": 0, "a": 5, ...}
        let json = std::fs::read_to_string(&vocab_path)
            .map_err(|e| format!("couldn't read {}: {e}", vocab_path.display()))?;
        let map: HashMap<String, usize> =
            serde_json::from_str(&json).map_err(|e| format!("bad vocab.json: {e}"))?;

        let size = map.values().max().map_or(0, |m| m + 1);
        let mut vocab = vec![None; size];
        for (token, id) in &map {
            let special = token.starts_with('<') || token == "|";
            if !special {
                vocab[*id] = Some(token.clone());
            }
        }
        let blank_id = map.get("<pad>").copied().unwrap_or(0);

        Ok(Self { session, vocab, blank_id })
    }

    fn recognize(&mut self, audio: &[f32]) -> Result<Vec<String>, String> {
        // wav2vec2 needs at least a few frames of audio
        if audio.len() < 16_000 / 4 {
            return Err("recording too short, try again".to_string());
        }

        let input = normalize(audio);
        let len = input.len();
        let tensor = Tensor::from_array(([1usize, len], input)).map_err(|e| e.to_string())?;

        let outputs = self
            .session
            .run(ort::inputs![tensor])
            .map_err(|e| format!("inference failed: {e}"))?;

        // logits: [1, frames, vocab_size]
        let (shape, logits) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("unexpected model output: {e}"))?;
        if shape.len() != 3 {
            return Err(format!("unexpected output shape {shape:?}"));
        }
        let frames = shape[1] as usize;
        let vocab_size = shape[2] as usize;

        Ok(ctc_greedy_decode(logits, frames, vocab_size, self.blank_id, &self.vocab))
    }
}

fn build_session(path: &Path, threads: usize) -> ort::Result<Session> {
    Ok(Session::builder()?
        .with_intra_threads(threads)?
        .commit_from_file(path)?)
}

/// wav2vec2 expects zero-mean, unit-variance audio.
fn normalize(audio: &[f32]) -> Vec<f32> {
    let n = audio.len() as f32;
    let mean = audio.iter().sum::<f32>() / n;
    let var = audio.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n;
    let std = (var + 1e-7).sqrt();
    audio.iter().map(|x| (x - mean) / std).collect()
}

/// Pick the most likely token per frame, merge repeats, drop blanks.
fn ctc_greedy_decode(
    logits: &[f32],
    frames: usize,
    vocab_size: usize,
    blank_id: usize,
    vocab: &[Option<String>],
) -> Vec<String> {
    let mut phonemes = Vec::new();
    let mut previous = None;

    for frame in logits.chunks(vocab_size).take(frames) {
        let best = frame
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(id, _)| id)
            .unwrap_or(blank_id);

        if Some(best) != previous && best != blank_id {
            if let Some(Some(p)) = vocab.get(best) {
                phonemes.push(p.clone());
            }
        }
        previous = Some(best);
    }

    phonemes
}