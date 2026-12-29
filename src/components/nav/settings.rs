use dioxus::prelude::*;
use icons::X;

use crate::downloads::{self, DownloadState, SETTINGS_FOCUS};
use crate::models::{loaded_model, model_dir, use_model_manager, ModelStatus};
use crate::state::*; // Language, ModelKind, use_settings

// ---------- edge-swipe drawer ----------

/// How far (in px) a finger must travel to open or close the drawer.
const SWIPE_DISTANCE: f64 = 50.0;

/// Allowed range for inference threads.
const MIN_THREADS: usize = 1;
const MAX_THREADS: usize = 4;

// ---------- opening Settings at one model ----------
// SETTINGS_FOCUS and open_settings_at live in downloads.rs, so every page can
// reach them; the drawer below watches SETTINGS_FOCUS.

/// The page id of a model's section, so the drawer can scroll to it.
fn section_id(kind: ModelKind) -> String {
    format!("model-{}", kind.label()).to_lowercase().replace(' ', "-")
}

/// x position of the first finger in a touch event.
fn touch_x(e: &TouchEvent) -> Option<f64> {
    e.touches().first().map(|t| t.client_coordinates().x)
}

#[component]
pub fn SettingsDrawer() -> Element {
    let mut open = use_signal(|| false);
    let mut settings = use_settings();
    let mut start_x = use_signal(|| None::<f64>);

    // colours for the current theme
    let dark = settings.read().dark_mode;
    let (panel, border, chip) = if dark {
        ("bg-gray-800 text-white", "border-gray-700", "bg-gray-700 text-gray-200")
    } else {
        ("bg-white text-black", "border-gray-200", "bg-gray-200 text-black")
    };
    let mut sounds_on = use_signal(|| crate::sfx::enabled().0);
    let mut vibration_on = use_signal(|| crate::sfx::enabled().1);
    let slide = if open() { "translate-x-0" } else { "translate-x-full" };

    // "Get it in Settings" from another page: open, switch the model on, and
    // scroll to its section once the drawer has slid in
    use_effect(move || {
        if let Some(kind) = SETTINGS_FOCUS() {
            settings.write().models.get_mut(kind).enabled = true;
            open.set(true);
            let id = section_id(kind);
            spawn(async move {
                let _ = document::eval(&format!(
                    "setTimeout(() => document.getElementById('{id}')?.scrollIntoView({{ behavior: 'smooth', block: 'center' }}), 350)"
                ));
            });
        }
    });
    // closing the drawer ends the highlight
    use_effect(move || {
        if !open() && SETTINGS_FOCUS.peek().is_some() {
            *SETTINGS_FOCUS.write() = None;
        }
    });

    rsx! {
        // strip along the right edge: swipe left from here (or click it) to open
        if !open() {
            div {
                class: "fixed top-0 right-0 z-40 h-full w-5 touch-none cursor-pointer flex items-center justify-end",
                ontouchstart: move |e| start_x.set(touch_x(&e)),
                ontouchmove: move |e| {
                    if let (Some(start), Some(x)) = (start_x(), touch_x(&e)) {
                        if start - x > SWIPE_DISTANCE {
                            open.set(true);
                            start_x.set(None);
                        }
                    }
                },
                ontouchend: move |_| start_x.set(None),
                // mouse fallback for desktop / web
                onclick: move |_| open.set(true),

                // small visible handle so you know where to swipe
                div { class: if dark { "h-16 w-1.5 mr-1 rounded-full bg-gray-500" } else { "h-16 w-1.5 mr-1 rounded-full bg-gray-300" } }
            }
        }

        // dark backdrop, tap to close
        div {
            class: if open() { "fixed inset-0 z-40 bg-black/40 transition-opacity opacity-100" } else { "fixed inset-0 z-40 bg-black/40 transition-opacity opacity-0 pointer-events-none" },
            onclick: move |_| open.set(false),
        }

        // the drawer: swipe right on it to close
        aside {
            class: "fixed top-0 right-0 z-50 h-full w-80 max-w-[85%] shadow-xl transition-transform duration-300 flex flex-col {panel} {slide}",
            ontouchstart: move |e| start_x.set(touch_x(&e)),
            ontouchmove: move |e| {
                if let (Some(start), Some(x)) = (start_x(), touch_x(&e)) {
                    if x - start > SWIPE_DISTANCE {
                        open.set(false);
                        start_x.set(None);
                    }
                }
            },
            ontouchend: move |_| start_x.set(None),

            div { class: "flex items-center justify-between p-4 border-b {border}",
                h2 { class: "text-lg font-semibold", "Settings" }
                button { onclick: move |_| open.set(false),
                    X { class: "size-5" }
                }
            }

            // scrolls if the settings don't fit on screen
            div { class: "flex-1 overflow-y-auto p-4 space-y-6",
                label { class: "flex items-center justify-between",
                    span { "Dark mode" }
                    input {
                        r#type: "checkbox",
                        checked: dark,
                        onchange: move |e| settings.write().dark_mode = e.checked(),
                    }
                }

                // sounds and vibration for answers, coins, boxes and level ups (sfx.rs)
                label { class: "flex items-center justify-between",
                    span { "Sounds" }
                    input {
                        r#type: "checkbox",
                        checked: sounds_on(),
                        onchange: move |e| {
                            crate::sfx::set_off("sounds_off", !e.checked());
                            sounds_on.set(e.checked());
                            if e.checked() {
                                crate::sfx::play(crate::sfx::Cue::Correct);
                            }
                        },
                    }
                }
                label { class: "flex items-center justify-between",
                    span { "Vibration" }
                    input {
                        r#type: "checkbox",
                        checked: vibration_on(),
                        onchange: move |e| {
                            crate::sfx::set_off("vibration_off", !e.checked());
                            vibration_on.set(e.checked());
                            if e.checked() {
                                crate::sfx::play(crate::sfx::Cue::Tap);
                            }
                        },
                    }
                }

                div { class: "space-y-2",
                    span { "Language" }
                    div { class: "flex gap-2",
                        for (lang , name) in [(Language::English, "English"), (Language::Italian, "Italiano")] {
                            button {
                                class: if settings.read().language == lang { "px-3 py-1 rounded bg-green-600 text-white".to_string() } else { format!("px-3 py-1 rounded {chip}") },
                                onclick: move |_| settings.write().language = lang,
                                "{name}"
                            }
                        }
                    }
                }

                LooksSection { chip, border }

                div { class: "space-y-4",
                    h3 { class: "text-base font-semibold", "AI models" }
                    for kind in ModelKind::ALL {
                        ModelSection { kind, chip, border }
                    }
                }

                // backups, restoring and starting over (backup.rs)
                crate::backup::DataSection { border, chip }

                // step 1 of the "Java piece": can Rust call our Kotlin code?
                crate::android_bridge::BridgeCheck {}

                // TEMPORARY test buttons: remove before release (REVISIT.md)
                crate::dev_tools::CelebrationTest {}
            }
        }
    }
}

// ---------- looks: themes, aura, shelves, voice ----------

/// Pick from the looks you own (bought in the Market or won in a loot box).
/// Free defaults are always there. New ones come from the Market.
#[component]
fn LooksSection(chip: &'static str, border: &'static str) -> Element {
    // bumped after a change, so this section reads the looks again
    let mut changed = use_signal(|| 0u32);
    let _ = changed();
    let looks = crate::store::read(crate::screens::market::data::owned_looks).unwrap_or_default();
    let streak = crate::store::read(|c| Ok(crate::screens::market::data::practice_streak(c))).unwrap_or(0);
    let groups: [(&str, &str, Option<String>); 4] = [
        ("theme", "Colours", None),
        (
            "aura",
            "Aura",
            Some(format!(
                "Practise days in a row and the screen starts to glow: gently from 3 days, brighter at 7, strongest at 14. You're on {streak} day{}.",
                if streak == 1 { "" } else { "s" }
            )),
        ),
        ("shelf_style", "Vault shelves", None),
        ("voice", "Narrator voice", None),
    ];

    rsx! {
        div { class: "space-y-4 pt-4 border-t {border}",
            h3 { class: "text-base font-semibold", "Themes" }
            for (category , heading , note) in groups {
                div { class: "space-y-2",
                    span { class: "text-sm font-medium", "{heading}" }
                    if let Some(text) = note {
                        p { class: "text-xs opacity-70", "{text}" }
                    }
                    div { class: "flex flex-wrap gap-2",
                        for look in looks.iter().filter(|l| l.category == category).cloned() {
                            button {
                                class: if look.active { "px-3 py-1 rounded text-sm bg-green-600 text-white".to_string() } else { format!("px-3 py-1 rounded text-sm {chip}") },
                                onclick: move |_| {
                                    let (category, key) = (look.category.clone(), look.key.clone());
                                    crate::store::write(|tx| crate::screens::market::data::set_active(tx, &category, &key));
                                    crate::components::refresh_palette();
                                    changed += 1;
                                },
                                "{look.name}"
                            }
                        }
                    }
                }
            }
            p { class: "text-xs opacity-60", "More themes, auras, shelves and voices are in the Market." }
        }
    }
}

// ---------- one model's settings ----------

#[component]
fn ModelSection(kind: ModelKind, chip: &'static str, border: &'static str) -> Element {
    let mut settings = use_settings();
    let status = use_model_manager().status;
    let cfg = settings.read().models.get(kind).clone();
    // opened from a "Get it" button for this model: ring it and pulse Download
    let focused = SETTINGS_FOCUS() == Some(kind);
    let section_class = if focused {
        format!("space-y-3 pt-4 border-t {border} rounded-xl ring-2 ring-green-500 p-3 -mx-1 bg-green-500/10")
    } else {
        format!("space-y-3 pt-4 border-t {border}")
    };

    // only show status for the model this section is about
    let status_text = match status() {
        ModelStatus::Loading(k) if k == kind => Some("Loading…".to_string()),
        // say which file is really in memory, not just which chip is picked
        ModelStatus::Ready(k) if k == kind => Some(match loaded_model() {
            Some((lk, id)) if lk == kind => {
                let name = downloads::model_file(kind, &id).map(|f| f.source.to_string()).unwrap_or(id);
                format!("Loaded · {name}")
            }
            _ => "Loaded".to_string(),
        }),
        ModelStatus::Failed(k, e) if k == kind => Some(format!("Failed: {e}")),
        _ => None,
    };

    rsx! {
        div { id: section_id(kind), class: section_class,
            if focused {
                p { class: "text-sm font-semibold text-green-600", "Tap Download below. It's free, and only needed once." }
            }
            label { class: "flex items-center justify-between",
                span { class: "font-medium", "{kind.label()}" }
                input {
                    r#type: "checkbox",
                    checked: cfg.enabled,
                    onchange: move |e| settings.write().models.get_mut(kind).enabled = e.checked(),
                }
            }

            if let Some(text) = status_text {
                p { class: "text-sm opacity-70", "{text}" }
            }

            // which model to use
            div { class: "flex flex-wrap gap-2",
                for (id , fallback) in downloads::choices(kind) {
                    button {
                        class: if cfg.model_id == id { "px-3 py-1 rounded text-sm bg-green-600 text-white".to_string() } else { format!("px-3 py-1 rounded text-sm {chip}") },
                        disabled: !cfg.enabled,
                        onclick: move |_| settings.write().models.get_mut(kind).model_id = id.to_string(),
                        {downloads::model_file(kind, id).map(|f| f.label).unwrap_or(fallback)}
                    }
                }
            }

            // download the model file from inside the app, where the app knows one
            if downloads::has_files(kind) {
                ModelDownload { kind, model_id: cfg.model_id.clone(), chip, highlight: focused }
            }

            // CPU threads: more is faster but uses more battery and gets the phone hot
            div { class: "flex items-center justify-between",
                span { class: "text-sm", "Threads" }
                div { class: "flex items-center gap-3",
                    button {
                        class: "px-2 rounded {chip}",
                        disabled: !cfg.enabled || cfg.threads <= MIN_THREADS,
                        onclick: move |_| {
                            let mut s = settings.write();
                            let threads = &mut s.models.get_mut(kind).threads;
                            *threads = threads.saturating_sub(1).max(MIN_THREADS);
                        },
                        "−"
                    }
                    span { class: "w-4 text-center", "{cfg.threads}" }
                    button {
                        class: "px-2 rounded {chip}",
                        disabled: !cfg.enabled || cfg.threads >= MAX_THREADS,
                        onclick: move |_| {
                            let mut s = settings.write();
                            let threads = &mut s.models.get_mut(kind).threads;
                            *threads = (*threads + 1).min(MAX_THREADS);
                        },
                        "+"
                    }
                }
            }
        }
    }
}

// ---------- downloading a model's file ----------

/// Download button, progress bar, or "ready" line for one model's file.
/// The download keeps going if Settings is closed.
#[component]
fn ModelDownload(kind: ModelKind, model_id: String, chip: &'static str, #[props(default)] highlight: bool) -> Element {
    let dl = downloads::use_download();
    let manager = use_model_manager();
    let settings = use_settings();

    // when this model's file arrives, load it (if the model is turned on)
    use_effect(move || {
        if let DownloadState::Done(k, id) = dl() {
            let cfg = settings.peek().models.get(kind).clone();
            // only if the file that arrived is the choice in use
            if k == kind && cfg.enabled && cfg.model_id == id {
                manager.load(kind, cfg);
            }
        }
    });

    let Some(file) = downloads::model_file(kind, &model_id) else {
        return rsx! { p { class: "text-sm opacity-70", "This choice can't be downloaded in the app yet." } };
    };
    let Some(dir) = model_dir(&model_id) else {
        return rsx! { p { class: "text-sm opacity-70", "Couldn't find the app's data folder." } };
    };
    let have = downloads::is_downloaded(kind, &model_id, &dir);
    let state = dl();
    let mine = state.is_for(kind, &model_id);
    let busy_elsewhere = matches!(state, DownloadState::Running { .. }) && !mine;
    // what to show: progress, an error, "ready", or the button
    let progress = match &state {
        DownloadState::Running { done, total, .. } if mine => Some((
            (state.fraction().unwrap_or(0.0) * 100.0).round(),
            downloads::progress_label(*done, *total),
        )),
        _ => None,
    };
    let failed = match &state {
        DownloadState::Failed(_, _, e) if mine => Some(e.clone()),
        _ => None,
    };
    let retry_dir = dir.clone();
    let retry_id = model_id.clone();
    let start_id = model_id.clone();

    rsx! {
        div { class: "space-y-2",
            if let Some((pct, label)) = progress {
                div { class: "h-2 w-full rounded-full overflow-hidden {chip}",
                    div { class: "h-full bg-green-600 transition-all", style: "width: {pct}%" }
                }
                p { class: "text-sm opacity-70", "Downloading… {label}" }
            } else if let Some(e) = failed {
                p { class: "text-sm text-red-500 break-words", "{e}" }
                button {
                    class: "px-3 py-1 rounded text-sm bg-green-600 text-white",
                    onclick: move |_| downloads::start(dl, kind, retry_id.clone(), retry_dir.clone()),
                    "Try again"
                }
            } else if have {
                p { class: "text-sm opacity-70", "Model file ready · {file.source}" }
            } else {
                button {
                    class: if highlight { "w-full px-3 py-3 rounded-xl text-base font-semibold bg-green-600 text-white animate-pulse disabled:opacity-50" } else { "px-3 py-1 rounded text-sm bg-green-600 text-white disabled:opacity-50" },
                    disabled: busy_elsewhere,
                    onclick: move |_| downloads::start(dl, kind, start_id.clone(), dir.clone()),
                    "Download model · {file.size_label}"
                }
                p { class: "text-xs opacity-60", "{file.source}" }
            }
        }
    }
}
