use dioxus::prelude::*;

use crate::audio::{Recorder, TARGET_RATE};
use crate::models::{model_dir, use_model, use_model_manager, ModelStatus};
use crate::state::{use_settings, ModelKind};

/// Test page for the pronunciation model: record yourself and see
/// which phonemes the model heard. Scoring against target sentences
/// comes once the lesson file exists.
#[component]
pub fn PracticeSpeak() -> Element {
    let status = use_model(ModelKind::Pronunciation);
    let manager = use_model_manager();
    let settings = use_settings();

    let mut recorder = use_signal(|| None::<Recorder>);
    let mut analyzing = use_signal(|| false);
    let mut result = use_signal(|| None::<Result<String, String>>);
    let mut seconds = use_signal(|| 0.0_f32);

    let dark = settings.read().dark_mode;
    let card = if dark { "bg-gray-800 text-white" } else { "bg-gray-100 text-black" };

    let secs = format!("{:.1}", seconds());
    let ready = matches!(status(), ModelStatus::Ready(ModelKind::Pronunciation));
    let recording = recorder.read().is_some();

    // what to show above the button
    let status_text = match status() {
        ModelStatus::Ready(ModelKind::Pronunciation) => None,
        ModelStatus::Loading(ModelKind::Pronunciation) => {
            Some("Loading pronunciation model…".to_string())
        }
        ModelStatus::Failed(ModelKind::Pronunciation, e) => {
            let folder = model_dir(&settings.read().models.pronunciation.model_id)
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            Some(format!("Couldn't load the model: {e}\n\nPut model.onnx and vocab.json in:\n{folder}"))
        }
        _ => Some("The pronunciation model is turned off in Settings.".to_string()),
    };

    let button_label = if recording {
        "Stop"
    } else if analyzing() {
        "Analyzing…"
    } else {
        "Record"
    };
    let button_class = if recording {
        "w-full py-4 rounded-xl text-lg font-semibold bg-red-600 text-white"
    } else {
        "w-full py-4 rounded-xl text-lg font-semibold bg-green-600 text-white disabled:opacity-50"
    };

    rsx! {
        div { class: "p-4 space-y-4",
            h1 { class: "text-xl font-semibold", "Speaking practice" }

            if let Some(text) = status_text {
                p { class: "p-3 rounded-lg text-sm whitespace-pre-wrap {card}", "{text}" }
            }

            button {
                class: button_class,
                disabled: !ready || analyzing(),
                onclick: move |_| {
                    // Take the recorder out first so the signal isn't
                    // borrowed while we set it again below.
                    let current = recorder.write().take();

                    match current {
                        // Stop: send the audio to the model thread
                        Some(rec) => {
                            let audio = rec.finish();
                            seconds.set(audio.len() as f32 / TARGET_RATE as f32);
                            analyzing.set(true);

                            let manager = manager.clone();
                            spawn(async move {
                                let phonemes = manager.recognize_phonemes(audio).await;
                                result.set(Some(phonemes.map(|p| p.join(" "))));
                                analyzing.set(false);
                            });
                        }
                        None => {
                            match Recorder::start() {
                                Ok(rec) => {
                                    result.set(None);
                                    recorder.set(Some(rec));
                                }
                                Err(e) => result.set(Some(Err(e))),
                            }
                        }
                    }
                },
                "{button_label}"
            }

            {
                match result() {
                    Some(Ok(phonemes)) => rsx! {
                        div { class: "p-3 rounded-lg space-y-1 {card}",
                            p { class: "text-sm opacity-70", "Heard ({secs}s):" }
                            p { class: "text-2xl tracking-wide",
                                if phonemes.is_empty() {
                                    "(nothing recognized)"
                                } else {
                                    "/{phonemes}/"
                                }
                            }
                        }
                    },
                    Some(Err(e)) => rsx! {
                        p { class: "p-3 rounded-lg text-sm text-red-500 {card}", "{e}" }
                    },
                    None => rsx! {},
                }
            }
        }
    }
}