//! First-launch model setup: after the microphone question, one pop-up says
//! what the app needs to download, picked for this phone's memory. One tap
//! starts it, and the downloads then run in the background, one after the
//! other, with a small progress strip above the tabs. The app stays usable
//! the whole time.
//!
//! "Later" closes the pop-up; Speaking and Books then show their own
//! "Get it" cards, which open Settings at the download.

use dioxus::prelude::*;
use icons::Download;
use rusqlite::params;

use crate::components::*;
use crate::downloads::{self, DownloadState};
use crate::models::{model_dir, use_model_manager};
use crate::state::{use_settings, ModelKind};
use crate::{mic_access, store};

/// Downloads still to start, in order: (kind, model id).
pub static SETUP_QUEUE: GlobalSignal<Vec<(ModelKind, &'static str)>> = Signal::global(Vec::new);

// ---------- what this phone gets ----------

/// The phone's memory in GB, from /proc/meminfo (Android and Linux). A phone
/// sold as "8 GB" reports a little less, about 7.3.
pub fn device_memory_gb() -> Option<f32> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kb: f32 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024.0 / 1024.0)
}

/// The story writer that fits a phone with this much memory: Gemma 4 E2B
/// needs about 4 GB free while writing, so only on 8 GB phones; Qwen3 1.7B
/// on 6 GB; the small Qwen3 0.6B otherwise.
pub fn story_model_for(memory_gb: f32) -> &'static str {
    if memory_gb >= 7.0 {
        downloads::GEMMA_E2B
    } else if memory_gb >= 5.0 {
        "llm-3b"
    } else {
        "llm-1b"
    }
}

/// What to download, in order: the listener first (speaking comes first, and
/// it's small), then the story writer. Leaves out files already on the phone.
pub fn recommended(memory_gb: f32) -> Vec<(ModelKind, &'static str)> {
    [(ModelKind::Pronunciation, "phoneme-small"), (ModelKind::Stories, story_model_for(memory_gb))]
        .into_iter()
        .filter(|(kind, id)| {
            downloads::model_file(*kind, id).is_some()
                && !model_dir(id).is_some_and(|dir| downloads::is_downloaded(*kind, id, &dir))
        })
        .collect()
}

/// What a model is for, in plain words.
fn purpose(kind: ModelKind) -> &'static str {
    match kind {
        ModelKind::Pronunciation => "The listener: checks how you sound",
        ModelKind::Stories => "The story writer: makes stories with your words",
        _ => "Speech recognition",
    }
}

fn setup_seen() -> bool {
    store::read(|c| c.query_row("SELECT value FROM meta WHERE key = 'models_setup_seen'", [], |r| r.get::<_, String>(0)))
        .is_some_and(|v| v == "1")
}

fn mark_setup_seen() {
    store::write(|tx| {
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('models_setup_seen', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params!["1"],
        )
    });
}

/// Queue downloads and make them the models in use. Starts at once if
/// nothing is downloading.
pub fn queue_downloads(list: Vec<(ModelKind, &'static str)>) {
    SETUP_QUEUE.write().extend(list);
}

// ---------- the pop-up and the background queue ----------

/// Mounted once in App, after MicWelcome. Shows the setup pop-up once, then
/// runs queued downloads in the background and shows a small progress strip.
#[component]
pub fn ModelSetup() -> Element {
    let theme = use_theme();
    let dl = downloads::use_download();
    let manager = use_model_manager();
    let mut settings = use_settings();

    let memory = use_hook(|| device_memory_gb());
    let picks = use_hook(|| recommended(memory.unwrap_or(4.0)));
    let mut show = use_signal(|| !setup_seen());
    // the strip: hidden by the learner until the next download starts
    let mut strip_hidden = use_signal(|| false);

    // nothing to download (already there): don't ask
    use_hook(|| {
        if picks.is_empty() && !setup_seen() {
            mark_setup_seen();
            show.set(false);
        }
    });

    // the queue: when nothing is running, start the next file
    use_effect(move || {
        let state = dl();
        let queue = SETUP_QUEUE();
        if matches!(state, DownloadState::Running { .. }) {
            return;
        }
        // a file just arrived: the listener loads now so Speaking is ready
        if let DownloadState::Done(kind, ref id) = state {
            let cfg = settings.peek().models.get(kind).clone();
            if kind == ModelKind::Pronunciation && cfg.enabled && cfg.model_id == *id {
                manager.load(kind, cfg);
            }
        }
        // a failed file waits for "Try again" in the strip
        if matches!(state, DownloadState::Failed(..)) {
            return;
        }
        if let Some(&(kind, id)) = queue.first() {
            SETUP_QUEUE.write().remove(0);
            // make it the model in use, switched on
            {
                let mut s = settings.write();
                let m = s.models.get_mut(kind);
                m.model_id = id.to_string();
                m.enabled = true;
            }
            if let Some(dir) = model_dir(id) {
                strip_hidden.set(false);
                downloads::start(dl, kind, id.to_string(), dir);
            }
        }
    });

    // ---- the pop-up, once, after the microphone question ----
    let popup = show() && !mic_access::MIC_WELCOME_OPEN();
    let total_label = picks
        .iter()
        .filter_map(|(k, id)| downloads::model_file(*k, id).map(|f| f.size_label))
        .collect::<Vec<_>>()
        .join(" + ");
    let memory_line = match memory {
        Some(gb) => theme.t("Picked for your phone ({gb} GB of memory).").replace("{gb}", &format!("{:.0}", gb.round())),
        None => theme.t("Picked to work on most phones.").to_string(),
    };
    let rows: Vec<(String, String, &'static str)> = picks
        .iter()
        .filter_map(|(k, id)| {
            downloads::model_file(*k, id).map(|f| (theme.t(purpose(*k)).to_string(), f.label.to_string(), f.size_label))
        })
        .collect();
    let start_list = picks.clone();
    let start = move |_: MouseEvent| {
        mark_setup_seen();
        show.set(false);
        queue_downloads(start_list.clone());
    };
    let later = move |_: MouseEvent| {
        mark_setup_seen();
        show.set(false);
    };

    // ---- the strip: what's downloading, without blocking anything ----
    let state = dl();
    let left = SETUP_QUEUE().len();
    let strip: Option<(String, f32, bool)> = match &state {
        DownloadState::Running { kind, done, total, .. } => Some((
            format!(
                "{} · {}{}",
                theme.t(match kind {
                    ModelKind::Pronunciation => "Downloading the listener",
                    ModelKind::Stories => "Downloading the story writer",
                    _ => "Downloading",
                }),
                downloads::progress_label(*done, *total),
                if left > 0 { format!(" · {}", theme.t("{n} more after this").replace("{n}", &left.to_string())) } else { String::new() }
            ),
            state.fraction().unwrap_or(0.0) * 100.0,
            false,
        )),
        DownloadState::Failed(..) => Some((theme.t("A download stopped. Check your connection.").to_string(), 0.0, true)),
        _ => None,
    };
    let retry = move |_: MouseEvent| {
        if let DownloadState::Failed(kind, id, _) = dl() {
            if let Some(dir) = model_dir(&id) {
                downloads::start(dl, kind, id, dir);
            }
        }
    };

    rsx! {
        if popup {
            div { class: "fixed inset-0 z-50 flex items-end justify-center bg-black/60 p-4 pb-8",
                div { class: "w-full max-w-md",
                    Card {
                        tone: Tone::Green,
                        icon: rsx! { Download { class: "size-5" } },
                        kicker: theme.t("One-time setup"),
                        title: theme.t("Download what the app needs"),
                        subtitle: memory_line,
                        div { class: "flex flex-col gap-2 pt-3",
                            for (what , name , size) in rows {
                                div { class: "flex items-center justify-between gap-3 text-sm",
                                    div { class: "flex flex-col",
                                        span { class: "font-semibold", "{what}" }
                                        span { class: "text-xs opacity-60", "{name}" }
                                    }
                                    span { class: "text-xs opacity-70 whitespace-nowrap", "{size}" }
                                }
                            }
                            p { class: "text-xs opacity-70 pt-1",
                                {theme.t("It all runs on your phone, so it works offline. Keep using the app while it downloads. Wi-Fi is best.")}
                            }
                            Button {
                                label: format!("{} · {}", theme.t("Download"), total_label),
                                icon: rsx! { Download { class: "size-4" } },
                                tone: Tone::Green,
                                full_width: true,
                                onclick: start,
                            }
                            button {
                                class: format!("py-2 text-sm opacity-70 {}", theme.text()),
                                onclick: later,
                                {theme.t("Later")}
                            }
                        }
                    }
                }
            }
        }

        if let Some((line, pct, failed)) = strip {
            if !strip_hidden() {
                div { class: format!("fixed left-3 right-3 bottom-24 z-30 rounded-2xl border shadow-lg p-3 flex flex-col gap-2 {} {}", theme.surface(), theme.line()),
                    div { class: "flex items-center gap-2 text-xs",
                        span { class: "flex-1", "{line}" }
                        if failed {
                            button { class: "font-semibold text-green-600", onclick: retry, {theme.t("Try again")} }
                        }
                        button { class: "opacity-60 px-1", onclick: move |_| strip_hidden.set(true), "✕" }
                    }
                    if !failed {
                        div { class: "h-1.5 w-full rounded-full overflow-hidden bg-black/10",
                            div { class: "h-full bg-green-600 transition-all", style: "width: {pct}%" }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bigger_phones_get_the_better_story_writer() {
        assert_eq!(story_model_for(3.6), "llm-1b");
        assert_eq!(story_model_for(5.5), "llm-3b");
        assert_eq!(story_model_for(7.3), downloads::GEMMA_E2B);
        assert_eq!(story_model_for(11.2), downloads::GEMMA_E2B);
    }
}
