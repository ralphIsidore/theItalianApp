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
use std::sync::{mpsc, Mutex};

use ort::session::Session;
use ort::value::Tensor;

use crate::state::{app_data_dir, use_settings, ModelKind, ModelSettings};
use crate::story_model::StoryModel;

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
    /// 16 kHz mono audio in, IPA phonemes out, each with when it was heard.
    RecognizePhonemes {
        audio: Vec<f32>,
        reply: oneshot::Sender<Result<Vec<HeardSound>, String>>,
    },
    /// Instructions, request and word grammar in, story text out.
    GenerateStory {
        system: String,
        user: String,
        grammar: String,
        max_tokens: usize,
        seed: u32,
        reply: oneshot::Sender<Result<String, String>>,
    },
    // Later: Transcribe { .. }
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

    /// Runs the pronunciation model on 16 kHz mono audio: the IPA sounds heard.
    pub async fn recognize_phonemes(&self, audio: Vec<f32>) -> Result<Vec<String>, String> {
        Ok(self.recognize_sounds(audio).await?.into_iter().map(|s| s.token).collect())
    }

    /// The same, with when each sound was heard and how sure the model was:
    /// what the speaking page colours the sound bar with.
    pub async fn recognize_sounds(&self, audio: Vec<f32>) -> Result<Vec<HeardSound>, String> {
        let (reply, answer) = oneshot::channel();
        self.tx
            .send(Command::RecognizePhonemes { audio, reply })
            .map_err(|_| "model worker has stopped".to_string())?;
        answer
            .await
            .map_err(|_| "model worker dropped the request".to_string())?
    }

    /// Runs the Stories model. Only words the grammar allows can come out.
    pub async fn generate_story(
        &self,
        system: String,
        user: String,
        grammar: String,
        max_tokens: usize,
        seed: u32,
    ) -> Result<String, String> {
        let (reply, answer) = oneshot::channel();
        self.tx
            .send(Command::GenerateStory { system, user, grammar, max_tokens, seed, reply })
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

    // story writing lives here, at the app's top, so it keeps going when you
    // leave the Books page
    use_story_writer_provider(manager.clone());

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

// ---------- writing stories in the background ----------

/// Where the story being written is. Shared by the whole app, so the Books
/// page can show it again after you've been somewhere else.
#[derive(Clone, PartialEq, Debug)]
pub enum StoryJob {
    Idle,
    Writing,
    /// the new book's id
    Done(String),
    Failed(StoryFailure),
}

/// Why no story came out.
#[derive(Clone, PartialEq, Debug)]
pub struct StoryFailure {
    /// what to say: English for `theme.t` if `translate`, else a model error as is
    pub message: String,
    pub translate: bool,
    /// why the last try was turned down, if it was
    pub why: Option<crate::stories::Rejection>,
    /// what the model wrote last time it was turned down
    pub draft: Option<String>,
}

/// Everything one story needs; taken when you tap Create.
pub struct StoryRequest {
    pub genre: String,
    pub options: crate::stories::StoryOptions,
    /// the Stories model's settings, to load it again if another page swapped it out
    pub settings: ModelSettings,
    /// the app's data folder (books are saved under it)
    pub root: PathBuf,
}

/// Starts stories and shows how they're going: `use_story_writer()`.
#[derive(Clone)]
pub struct StoryWriter {
    pub job: Signal<StoryJob>,
    tx: futures_channel::mpsc::UnboundedSender<StoryRequest>,
}

impl StoryWriter {
    /// Start writing. Does nothing if a story is already being written.
    pub fn start(&self, request: StoryRequest) {
        let mut job = self.job;
        if *job.peek() == StoryJob::Writing {
            return;
        }
        job.set(StoryJob::Writing);
        if self.tx.unbounded_send(request).is_err() {
            job.set(StoryJob::Failed(StoryFailure {
                message: "model worker has stopped".into(),
                translate: false,
                why: None,
                draft: None,
            }));
        }
    }

    /// Forget a finished or failed story (after it's been shown).
    pub fn clear(&self) {
        let mut job = self.job;
        if *job.peek() != StoryJob::Writing {
            job.set(StoryJob::Idle);
        }
    }
}

pub fn use_story_writer() -> StoryWriter {
    use_context::<StoryWriter>()
}

fn use_story_writer_provider(manager: ModelManager) {
    let job = use_signal(|| StoryJob::Idle);
    let writer = use_hook(move || {
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<StoryRequest>();
        // this task belongs to App, so it lives as long as the app does
        spawn(async move {
            let mut job = job;
            while let Some(request) = rx.next().await {
                let outcome = write_story(&manager, request).await;
                job.set(outcome);
            }
        });
        StoryWriter { job, tx }
    });
    use_context_provider(|| writer);
}

/// Up to three tries: plan, let the model write, check the story at your
/// level, save it. The model works on its own thread; this only waits.
async fn write_story(manager: &ModelManager, request: StoryRequest) -> StoryJob {
    use crate::stories;
    let StoryRequest { genre, options, settings, root } = request;
    let mut failure = StoryFailure {
        message: "The story didn't come out right. Try again.".into(),
        translate: true,
        why: None,
        draft: None,
    };
    for attempt in 0..3u64 {
        let try_opts = stories::StoryOptions { seed: options.seed + attempt, ..options.clone() };
        let plan = match crate::store::read(|c| Ok(stories::plan_story(c, &genre, &try_opts))) {
            Some(Ok(plan)) => plan,
            Some(Err(e)) => {
                failure.message = e.message().into();
                failure.why = None;
                break;
            }
            None => {
                failure.why = Some(stories::Rejection { reason: "your words couldn't be read", words: Vec::new() });
                break;
            }
        };
        // another page may have swapped the model out while you were away;
        // if it's still loaded this costs nothing
        manager.load(ModelKind::Stories, settings.clone());
        match manager
            .generate_story(plan.system.clone(), plan.user.clone(), plan.grammar.clone(), plan.max_tokens, try_opts.seed as u32)
            .await
        {
            Ok(answer) => {
                // the model plans first: keep only the story part
                let text = stories::story_text(&answer);
                match crate::store::read(|c| Ok(stories::check_story(c, &text, &plan))) {
                    Some(Ok(())) => {
                        // titled with the name the model picked ("Giulia al mare")
                        let title = stories::story_title(&plan, &text);
                        return match stories::save_story(&root, &title, &text, try_opts.seed) {
                            Ok(id) => StoryJob::Done(id),
                            Err(e) => StoryJob::Failed(StoryFailure {
                                message: e.message().into(),
                                translate: true,
                                why: None,
                                draft: Some(text),
                            }),
                        };
                    }
                    Some(Err(reason)) => {
                        failure.why = Some(reason); // didn't pass the check: try again
                        failure.draft = Some(text);
                    }
                    None => {
                        failure.why = Some(stories::Rejection { reason: "your words couldn't be read", words: Vec::new() });
                        failure.draft = Some(text);
                    }
                }
            }
            Err(e) => {
                failure = StoryFailure { message: e, translate: false, why: None, draft: None };
                break;
            }
        }
    }
    StoryJob::Failed(failure)
}

// ---------- which model file is in memory ----------

/// The kind and model id (`ModelSettings::model_id`) of the model in memory,
/// so screens can say which one is really in use. Set by the worker thread.
static IN_MEMORY: Mutex<Option<(ModelKind, String)>> = Mutex::new(None);

fn set_in_memory(value: Option<(ModelKind, String)>) {
    if let Ok(mut slot) = IN_MEMORY.lock() {
        *slot = value;
    }
}

/// Which model is loaded right now: its kind and model id. Read it where you
/// also read `status`, so the screen updates when a model loads.
pub fn loaded_model() -> Option<(ModelKind, String)> {
    IN_MEMORY.lock().ok().and_then(|slot| slot.clone())
}

// ---------- worker thread ----------

struct Loaded {
    kind: ModelKind,
    settings: ModelSettings,
    model: Model,
}

enum Model {
    Pronunciation(PhonemeModel),
    Stories(StoryModel),
    /// Transcription isn't wired up yet.
    Placeholder,
}

/// Run this thread (and the threads it starts) at a lower priority, so heavy
/// model work never makes the screen stutter. Linux and Android only: there
/// the priority is per thread. Elsewhere it does nothing.
fn lower_this_threads_priority() {
    #[cfg(any(target_os = "android", target_os = "linux"))]
    {
        extern "C" {
            fn setpriority(which: i32, who: u32, prio: i32) -> i32;
        }
        // PRIO_PROCESS with who = 0 means "this thread" on Linux; 10 is "nice"
        unsafe {
            setpriority(0, 0, 10);
        }
    }
}

fn worker(rx: mpsc::Receiver<Command>, status: futures_channel::mpsc::UnboundedSender<ModelStatus>) {
    lower_this_threads_priority();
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
                set_in_memory(None);
                send(ModelStatus::Loading(kind));

                match load_model(kind, &settings) {
                    Ok(model) => {
                        set_in_memory(Some((kind, settings.model_id.clone())));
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
                set_in_memory(None);
                send(ModelStatus::Unloaded);
            }

            Command::RecognizePhonemes { audio, reply } => {
                let result = match loaded.as_mut() {
                    Some(Loaded { model: Model::Pronunciation(m), .. }) => m.recognize(&audio),
                    _ => Err("the pronunciation model isn't loaded".to_string()),
                };
                let _ = reply.send(result);
            }

            Command::GenerateStory { system, user, grammar, max_tokens, seed, reply } => {
                let result = match loaded.as_ref() {
                    Some(Loaded { model: Model::Stories(m), .. }) => m.generate(&system, &user, &grammar, max_tokens, seed),
                    _ => Err("the Stories model isn't loaded".to_string()),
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
        ModelKind::Stories => StoryModel::load(&dir, settings.threads).map(Model::Stories),
        // TODO: whisper-rs for Transcription.
        ModelKind::Transcription => {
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

    fn recognize(&mut self, audio: &[f32]) -> Result<Vec<HeardSound>, String> {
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

        let seconds_per_frame = audio.len() as f32 / 16_000.0 / frames.max(1) as f32;
        Ok(ctc_timed_decode(logits, frames, vocab_size, self.blank_id, &self.vocab, seconds_per_frame))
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

/// One sound the pronunciation model heard.
#[derive(Clone, PartialEq, Debug)]
pub struct HeardSound {
    /// IPA token from the model's vocabulary ("tʃ", "a", "ʎ")
    pub token: String,
    /// when it started and ended, in seconds from the start of the recording
    pub start: f32,
    pub end: f32,
    /// how sure the model was, 0.0 to 1.0 (its average probability over those
    /// frames): low means the sound was unclear even if it was the right one
    pub prob: f32,
}

/// Like `ctc_greedy_decode`, keeping each sound's time and certainty.
fn ctc_timed_decode(
    logits: &[f32],
    frames: usize,
    vocab_size: usize,
    blank_id: usize,
    vocab: &[Option<String>],
    seconds_per_frame: f32,
) -> Vec<HeardSound> {
    let mut sounds: Vec<HeardSound> = Vec::new();
    // the run of frames we're in: (token id, first frame, sum of probabilities, frames)
    let mut run: Option<(usize, usize, f32, usize)> = None;
    let mut finish = |run: Option<(usize, usize, f32, usize)>, end_frame: usize, sounds: &mut Vec<HeardSound>| {
        if let Some((id, first, sum, n)) = run {
            if id != blank_id {
                if let Some(Some(token)) = vocab.get(id) {
                    sounds.push(HeardSound {
                        token: token.clone(),
                        start: first as f32 * seconds_per_frame,
                        end: end_frame as f32 * seconds_per_frame,
                        prob: sum / n.max(1) as f32,
                    });
                }
            }
        }
    };
    for (f, frame) in logits.chunks(vocab_size).take(frames).enumerate() {
        let (best, best_logit) = frame
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(id, v)| (id, *v))
            .unwrap_or((blank_id, 0.0));
        // softmax probability of the best token
        let total: f32 = frame.iter().map(|v| (v - best_logit).exp()).sum();
        let prob = 1.0 / total.max(1.0);
        match run {
            Some((id, first, sum, n)) if id == best => run = Some((id, first, sum + prob, n + 1)),
            _ => {
                finish(run, f, &mut sounds);
                run = Some((best, f, prob, 1));
            }
        }
    }
    finish(run, frames, &mut sounds);
    sounds
}

/// Pick the most likely token per frame, merge repeats, drop blanks.
#[allow(dead_code)]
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