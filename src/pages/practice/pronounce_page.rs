//! Speaking practice: read a phrase or sentence aloud and watch it: a live
//! sound bar while you talk, then your recording coloured sound by sound
//! (green right, yellow unclear, red off), a big accuracy score, and each word
//! to tap and hear. Then see each word turn
//! green, yellow or red, and give familiar words the spoken greens they need
//! for mastery.
//!
//! What you say comes from `speaking::speak_items`: phrases (the word list and
//! phrase packs), sentences from your books, and one preview phrase you haven't
//! unlocked yet. Texts come back on a schedule until they've been green three
//! times, so they stick. Each text gets up to three tries per round.

use dioxus::prelude::*;
use icons::{ArrowRight, Coins, Mic, RotateCcw, Square, Volume2};

use crate::app_data::use_app_data;
use crate::audio::{Recorder, TARGET_RATE};
use crate::components::*;
use super::reward::RoundReward; // the end-of-round screen (pages/practice/reward.rs)
use crate::mic_access::MicAccess; // asks for the microphone when it's off (src/mic_access.rs)
use crate::models::{use_model, use_model_manager, ModelStatus};
use crate::progress::{self, Answer, AnswerResult, Track};
use crate::speaking::{self, SpeakItem, SpeakScore, SpeechEnd, Verdict};
use crate::state::{self, use_settings, ModelKind};
use crate::{speech, store};

/// Things to say in one round.
const ROUND_SIZE: usize = 5;
/// After this many tries without a pass, "Come back to it later" stands out.
const MAX_TRIES: u32 = 3;
/// Bars in the sound bar.
const BAR_COUNT: usize = 48;

fn load_round() -> Vec<SpeakItem> {
    let Some(root) = state::app_data_dir() else { return Vec::new() };
    store::read(|c| speaking::speak_items(c, &root, ROUND_SIZE, progress::speaking_greens_needed())).unwrap_or_default()
}

fn answer_result(v: Verdict) -> AnswerResult {
    match v {
        Verdict::Green => AnswerResult::Green,
        Verdict::Yellow => AnswerResult::Yellow,
        Verdict::Red => AnswerResult::Red,
    }
}

#[component]
pub fn PracticeSpeak() -> Element {
    let theme = use_theme();
    let data = use_app_data();
    let status = use_model(ModelKind::Pronunciation);
    let settings = use_settings();
    let manager = use_model_manager();

    let mut items = use_signal(load_round);
    let mut index = use_signal(|| 0usize);
    let mut tries = use_signal(|| 0u32);
    let mut recorder = use_signal(|| None::<Recorder>);
    let mut analyzing = use_signal(|| false);
    let mut scored = use_signal(|| None::<SpeakScore>);
    let mut error = use_signal(|| None::<String>);
    // is the microphone on? MicAccess flips this when the learner allows it
    let mut mic_on = use_signal(crate::permissions::mic_allowed);
    // the live sound bar while recording, and your recording's bars afterwards
    let mut live = use_signal(Vec::<f32>::new);
    let mut bars = use_signal(Vec::<f32>::new);
    let mut duration = use_signal(|| 0.0f32);
    // the word tapped for details
    let mut picked = use_signal(|| None::<usize>);
    // every sound the listener heard last try, as it wrote them
    let mut heard_raw = use_signal(String::new);
    // texts moved to the end of this round with "Come back to it later"
    let mut later = use_signal(Vec::<String>::new);
    // round totals
    let mut greens = use_signal(|| 0u32);
    let mut coins = use_signal(|| 0u32);
    let mut xp = use_signal(|| 0.0f32);
    // words that moved up this round
    let mut moved = use_signal(Vec::<String>::new);

    let ready = matches!(status(), ModelStatus::Ready(ModelKind::Pronunciation));
    // the listener isn't ready: say so plainly, with one button that opens
    // Settings at the download (no file names, no folders)
    // already on its way (the first-launch setup or Settings): show progress, not "Get it"
    let dl_state = crate::downloads::use_download()();
    let downloading = match &dl_state {
        crate::downloads::DownloadState::Running { kind: ModelKind::Pronunciation, done, total, .. } => {
            Some(format!("{} {}", theme.t("Downloading the listener…"), crate::downloads::progress_label(*done, *total)))
        }
        _ => None,
    };
    let needs_listener = downloading.is_none()
        && (matches!(status(), ModelStatus::Failed(ModelKind::Pronunciation, _))
            || crate::downloads::needs_download(ModelKind::Pronunciation, &settings.read().models.pronunciation));
    let status_line: Option<String> = match status() {
        ModelStatus::Loading(ModelKind::Pronunciation) => Some(theme.t("Getting the listener ready…").to_string()),
        _ => None,
    };

    let list = items();
    let header = rsx! {
        ScreenHeader { title: theme.t("Speaking"), size: Size::Sm }
    };

    // nothing to say yet
    if list.is_empty() {
        return rsx! {
            div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
                {header}
                div { class: "px-4 flex flex-col gap-4",
                    Card {
                        title: theme.t("Nothing to say yet"),
                        subtitle: theme.t("Learn a few words in Matching first: phrases and story sentences with them show up here."),
                    }
                }
            }
        };
    }

    // round done: the reward screen
    if index() >= list.len() {
        let line = theme.t("{g} of {n} green").replace("{g}", &greens().to_string()).replace("{n}", &list.len().to_string());
        return rsx! {
            RoundReward {
                game: theme.t("Speaking"),
                score: line,
                // 90% or more green: a great round (coins are likelier)
                great: greens() as usize * 10 >= list.len() * 9,
                coins: coins(),
                xp: xp(),
                words: moved(),
                on_again: move |_| {
                    items.set(load_round());
                    index.set(0);
                    tries.set(0);
                    scored.set(None);
                    greens.set(0);
                    coins.set(0);
                    xp.set(0.0);
                    moved.set(Vec::new());
                    later.set(Vec::new());
                },
            }
        };
    }

    let item = list[index()].clone();
    let recording = recorder.read().is_some();
    let result = scored();
    // Next only once it's green or nearly (yellow); a red try means try
    // again, or come back to it later in the round
    let passed = matches!(&result, Some(r) if r.verdict != Verdict::Red);

    let kicker = theme.t("{i} of {n}").replace("{i}", &(index() + 1).to_string()).replace("{n}", &list.len().to_string());
    let (source_label, source_tone) = match item.source {
        "review" => (theme.t("Again, to make it stick"), Tone::Blue),
        "book" => (theme.t("From your books"), Tone::Pink),
        "teaser" => (theme.t("Preview: not unlocked yet"), Tone::Neutral),
        _ => (theme.t("Phrase"), Tone::Gold),
    };
    let verdict_line = result.as_ref().map(|r| match r.verdict {
        Verdict::Green => theme.t("Perfetto! That one's green.").to_string(),
        Verdict::Yellow => theme.t("Almost. Tap a yellow or red word to hear it, then try again.").to_string(),
        Verdict::Red => theme.t("Not quite. Listen, then say it slowly.").to_string(),
    });

    // stopping (a tap, or the quiet after you finish talking) sends the audio
    // to the model thread, then scores each sound
    let item_for_record = item.clone();
    let finish_recording = move || {
        let Some(rec) = recorder.write().take() else { return };
        {
            {
                let audio = rec.finish();
                if (audio.len() as f32) < TARGET_RATE as f32 * 0.4 {
                    error.set(Some(theme.t("That was too short. Hold the button a little longer.").to_string()));
                    return;
                }
                bars.set(speaking::loudness_bars(&audio, BAR_COUNT));
                duration.set(audio.len() as f32 / TARGET_RATE as f32);
                analyzing.set(true);
                let manager = manager.clone();
                let item = item_for_record.clone();
                spawn(async move {
                    match manager.recognize_sounds(audio).await {
                        Ok(heard) => {
                            heard_raw.set(heard.iter().map(|h| h.token.as_str()).collect::<Vec<_>>().join(" "));
                            let tokens: Vec<(String, f32, f32, f32)> =
                                heard.into_iter().map(|h| (h.token, h.start, h.end, h.prob)).collect();
                            let target = speaking::target_sounds(&item.text);
                            let result = speaking::score_timed(&target, &speaking::heard_timed(&tokens));
                            // save the try, and give each familiar word (and the phrase) its spoken result
                            let outcome = store::write(|tx| {
                                speaking::save_attempt(tx, &item, &result)?;
                                let mut added = (0u32, 0.0f32, Vec::<String>::new());
                                for term in item.term_ids.iter().chain(item.phrase_id.iter()) {
                                    let answer = Answer {
                                        term_id: term.clone(),
                                        activity: "pronounce.repeat".to_string(),
                                        track: Track::Speaking,
                                        result: answer_result(result.verdict),
                                        was_new: false,
                                        response_ms: None,
                                    };
                                    let o = progress::record_answer(tx, &answer)?;
                                    added.0 += o.coins_added;
                                    added.1 += o.xp_added;
                                    added.2.extend(o.status_changes.into_iter().map(|(term, _)| term));
                                }
                                Ok(added)
                            });
                            if let Some((c, x, terms)) = outcome {
                                coins.set(coins() + c);
                                xp.set(xp() + x);
                                for term in terms {
                                    let text = store::read(|c| {
                                        c.query_row("SELECT text FROM terms WHERE id = ?1", rusqlite::params![term], |r| r.get::<_, String>(0))
                                    })
                                    .unwrap_or(term);
                                    if !moved.read().contains(&text) {
                                        moved.write().push(text);
                                    }
                                }
                            }
                            if result.verdict == Verdict::Green {
                                greens.set(greens() + 1);
                            }
                            crate::sfx::play(match result.verdict {
                                Verdict::Green => crate::sfx::Cue::Correct,
                                Verdict::Yellow => crate::sfx::Cue::Tap,
                                Verdict::Red => crate::sfx::Cue::Wrong,
                            });
                            tries.set(tries() + 1);
                            // open the first word that needs work
                            picked.set(result.words.iter().position(|w| w.verdict != Verdict::Green));
                            scored.set(Some(result));
                            data.refresh_after_practice();
                        }
                        Err(e) => error.set(Some(e)),
                    }
                    analyzing.set(false);
                });
            }
        }
    };
    let finish_for_record = finish_recording.clone();
    let record = move |_: MouseEvent| {
        if recorder.read().is_some() {
            let mut finish = finish_for_record.clone();
            finish();
            return;
        }
        {
            match Recorder::start() {
                Ok(rec) => {
                    error.set(None);
                    scored.set(None);
                    picked.set(None);
                    heard_raw.set(String::new());
                    bars.set(Vec::new());
                    live.set(Vec::new());
                    // the live sound bar: a small thread reads the mic level ~12 times a second
                    let meter = rec.meter();
                    let (tx, mut rx) = futures_channel::mpsc::unbounded::<f32>();
                    std::thread::spawn(move || {
                        while meter.running() {
                            std::thread::sleep(std::time::Duration::from_millis(80));
                            if tx.unbounded_send(meter.level()).is_err() {
                                break;
                            }
                        }
                    });
                    // stop by itself about a second after you finish talking
                    let mut finish = finish_for_record.clone();
                    spawn(async move {
                        use futures_util::StreamExt;
                        let mut end = SpeechEnd::new();
                        while let Some(level) = rx.next().await {
                            {
                                let mut l = live.write();
                                l.push(level);
                                let len = l.len();
                                if len > BAR_COUNT {
                                    l.drain(..len - BAR_COUNT);
                                }
                            }
                            if end.push(level) {
                                finish();
                                break;
                            }
                        }
                    });
                    recorder.set(Some(rec));
                }
                Err(e) => error.set(Some(e)),
            }
        }
    };

    let next = move |_: MouseEvent| {
        index.set(index() + 1);
        tries.set(0);
        scored.set(None);
        picked.set(None);
        heard_raw.set(String::new());
        bars.set(Vec::new());
        error.set(None);
    };
    // the first time: to the end of this round. The second time: on to the
    // next one (it comes back on its review schedule, since the try was saved)
    let later_text = item.text.clone();
    let come_back_later = move |_: MouseEvent| {
        let i = index();
        let first_time = !later.read().contains(&later_text);
        if first_time {
            later.write().push(later_text.clone());
            let mut list = items.write();
            if i < list.len() {
                let it = list.remove(i);
                list.push(it);
            }
        } else {
            index.set(i + 1);
        }
        tries.set(0);
        scored.set(None);
        picked.set(None);
        heard_raw.set(String::new());
        bars.set(Vec::new());
        error.set(None);
    };

    let text_to_hear = item.text.clone();
    let mic_label = if recording {
        theme.t("Listening… tap when done, or just stop talking")
    } else if analyzing() {
        theme.t("Listening…")
    } else if result.is_some() {
        theme.t("Try again")
    } else {
        theme.t("Say it")
    };
    let mic_icon = if recording { rsx! { Square { class: "size-5" } } } else { rsx! { Mic { class: "size-5" } } };
    let mic_tone = if recording { Tone::Coral } else { Tone::Green };
    let tries_line = theme.t("Try {t}").replace("{t}", &tries().to_string());
    let stuck = tries() >= MAX_TRIES && !passed;
    let later_variant = if stuck { ButtonVariant::Solid } else { ButtonVariant::Outline };
    // what the listener heard, for the "What it heard" panel
    let expected_all: String = speaking::target_sounds(&item.text)
        .iter()
        .map(|w| w.sounds.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("  ·  ");
    let heard_all = heard_raw();
    let show_heard = result.is_some();

    // the sound bar: live while recording, your recording coloured by sound afterwards
    let tone_class = |v: Option<Verdict>| -> &'static str {
        match v {
            Some(Verdict::Green) => theme.tone(Tone::Green).fill,
            Some(Verdict::Yellow) => theme.tone(Tone::Gold).fill,
            Some(Verdict::Red) => theme.tone(Tone::Coral).fill,
            None => theme.tone(Tone::Neutral).fill,
        }
    };
    let bar_cells: Vec<(usize, String, f32)> = if recording {
        let l = live();
        let pad = BAR_COUNT.saturating_sub(l.len());
        (0..BAR_COUNT)
            .map(|i| {
                let v = if i < pad { 0.0 } else { l[i - pad] };
                (i, format!("flex-1 rounded-full transition-all duration-75 {}", theme.tone(Tone::Coral).fill), (v * 100.0).max(6.0))
            })
            .collect()
    } else {
        let b = bars();
        let secs = duration();
        b.iter()
            .enumerate()
            .map(|(i, v)| {
                let t = (i as f32 + 0.5) / b.len().max(1) as f32 * secs;
                let verdict = result.as_ref().and_then(|r| speaking::verdict_at(r, t));
                (i, format!("flex-1 rounded-full {}", tone_class(verdict)), (v * 100.0).max(6.0))
            })
            .collect()
    };
    let show_bar = recording || !bars().is_empty();

    // the big number
    let accuracy = result.as_ref().map(|r| r.accuracy);
    let (acc_text, acc_class) = match accuracy {
        Some(a) => (
            format!("{a}%"),
            format!(
                "text-5xl font-extrabold {}",
                if a >= 80 { theme.tone(Tone::Green).fg } else if a >= 60 { theme.tone(Tone::Gold).fg } else { theme.tone(Tone::Coral).fg }
            ),
        ),
        None => (String::new(), String::new()),
    };

    // the words: tap one to hear it and see its sounds
    // (index, shown word, word to speak, class): the word twice, since rsx uses both
    let word_chips: Vec<(usize, String, String, String)> = match &result {
        Some(r) => r
            .words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let tone = match w.verdict {
                    Verdict::Green => theme.tone(Tone::Green),
                    Verdict::Yellow => theme.tone(Tone::Gold),
                    Verdict::Red => theme.tone(Tone::Coral),
                };
                let ring = if picked() == Some(i) { "ring-2 ring-offset-1" } else { "" };
                (i, w.word.clone(), w.word.clone(), format!("px-3 py-1.5 rounded-xl text-lg font-bold border-2 {} {} {}", tone.soft, tone.border, ring))
            })
            .collect(),
        None => speaking::target_sounds(&item.text)
            .into_iter()
            .enumerate()
            .map(|(i, w)| (i, w.word.clone(), w.word, "px-1 text-2xl font-bold".to_string()))
            .collect(),
    };
    let detail = match (&result, picked()) {
        (Some(r), Some(i)) => r.words.get(i).map(|w| {
            let line = if w.verdict == Verdict::Green {
                theme.t("Spot on: {e}").replace("{e}", &w.expected)
            } else if w.heard.is_empty() {
                theme.t("Expected {e}, heard nothing").replace("{e}", &w.expected)
            } else {
                theme.t("Expected {e}, heard {h}").replace("{e}", &w.expected).replace("{h}", &w.heard)
            };
            (w.word.clone(), line)
        }),
        _ => None,
    };

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader { title: theme.t("Speaking"), kicker, size: Size::Sm }
            div { class: "px-4 flex flex-col gap-5",
                super::game_kit::RoundBar { done: index() + scored().is_some() as usize, total: list.len(), tone: Tone::Green, xp: xp() }

                if let Some(line) = status_line {
                    Card { title: line }
                }
                if let Some(line) = downloading {
                    Card { title: line }
                }
                if needs_listener {
                    Card {
                        tone: Tone::Green,
                        icon: rsx! { Mic { class: "size-5" } },
                        kicker: theme.t("One quick step"),
                        title: theme.t("Get the listener"),
                        subtitle: theme.t("Speaking needs a free download that checks how you sound. It runs on your phone, so it works offline. You only do this once."),
                        action_label: theme.t("Get it"),
                        on_action: move |_| crate::downloads::open_settings_at(ModelKind::Pronunciation),
                    }
                }

                div { class: "flex flex-col items-center gap-3 pt-2 text-center",
                    Pill { label: source_label, tone: source_tone, size: Size::Sm }
                    div { class: "flex flex-wrap justify-center gap-2",
                        for (i , word , spoken , class) in word_chips {
                            button {
                                class: class,
                                disabled: recording,
                                onclick: move |_| {
                                    // not while recording: the mic would hear the phone
                                    if recorder.peek().is_none() {
                                        speech::say(&spoken);
                                        picked.set(Some(i));
                                    }
                                },
                                "{word}"
                            }
                        }
                    }
                    Button {
                        icon: rsx! { Volume2 { class: "size-5" } },
                        label: theme.t("Hear it"),
                        variant: ButtonVariant::Outline,
                        tone: Tone::Blue,
                        // the mic would record the phone's own voice
                        disabled: recording || analyzing(),
                        onclick: move |_| speech::say(&text_to_hear),
                    }
                }

                // accuracy and the sound bar
                if show_bar {
                    div { class: format!("rounded-[22px] border p-4 flex flex-col gap-3 {} {}", theme.surface(), theme.line()),
                        if accuracy.is_some() {
                            div { class: "flex items-end justify-between",
                                span { class: format!("text-sm {}", theme.muted()), {theme.t("Accuracy")} }
                                span { class: acc_class, "{acc_text}" }
                            }
                        }
                        div { class: "flex items-center gap-[3px] h-16",
                            for (i , class , pct) in bar_cells {
                                div { key: "{i}", class: class, style: "height: {pct}%" }
                            }
                        }
                        if accuracy.is_some() {
                            div { class: format!("flex justify-center gap-4 text-xs {}", theme.muted()),
                                span { class: theme.tone(Tone::Green).fg, {theme.t("● right")} }
                                span { class: theme.tone(Tone::Gold).fg, {theme.t("● unclear")} }
                                span { class: theme.tone(Tone::Coral).fg, {theme.t("● off")} }
                            }
                        }
                    }
                }

                if let Some((word, line)) = detail {
                    div { class: format!("rounded-2xl border p-3 flex items-center gap-3 {} {}", theme.surface(), theme.line()),
                        span { class: "font-bold text-lg", "{word}" }
                        span { class: format!("text-sm flex-1 {}", theme.muted()), "{line}" }
                    }
                } else if show_heard {
                    p { class: format!("text-center text-xs {}", theme.muted()), {theme.t("Tap a word to see what the app heard.")} }
                }

                // the raw sounds: what it expected and what the listener wrote down
                if show_heard {
                    details { class: format!("rounded-2xl border p-3 text-xs {} {}", theme.surface(), theme.line()),
                        summary { class: "font-semibold cursor-pointer", {theme.t("What it heard")} }
                        div { class: "pt-2 flex flex-col gap-1.5",
                            span { class: theme.muted(), {theme.t("Expected")} }
                            span { class: "font-mono break-words", "{expected_all}" }
                            span { class: theme.muted(), {theme.t("Heard")} }
                            span { class: "font-mono break-words", "{heard_all}" }
                        }
                    }
                }

                if let Some(line) = verdict_line {
                    p { class: "text-center font-semibold", "{line}" }
                }
                if tries() > 0 && !passed {
                    p { class: format!("text-center text-xs {}", theme.muted()), "{tries_line}" }
                }
                if let Some(e) = error() {
                    p { class: format!("text-center text-sm {}", theme.tone(Tone::Coral).fg), "{e}" }
                }

                if passed && !recording {
                    Button {
                        label: theme.t("Next"),
                        icon: rsx! { ArrowRight { class: "size-4" } },
                        tone: Tone::Green,
                        full_width: true,
                        onclick: next,
                    }
                }
                if !mic_on() {
                    MicAccess { on_allowed: move |_| mic_on.set(true) }
                } else {
                    Button {
                        label: mic_label,
                        icon: mic_icon,
                        tone: mic_tone,
                        active: recording,
                        loading: analyzing(),
                        disabled: !ready || analyzing(),
                        variant: if passed && !recording { ButtonVariant::Outline } else { ButtonVariant::Solid },
                        full_width: true,
                        onclick: record,
                    }
                }
                if tries() > 0 && !passed && !recording && !analyzing() {
                    Button {
                        label: theme.t("Come back to it later"),
                        icon: rsx! { RotateCcw { class: "size-4" } },
                        variant: later_variant,
                        tone: Tone::Blue,
                        full_width: true,
                        onclick: come_back_later,
                    }
                }

                if coins() > 0 {
                    div { class: "flex justify-center",
                        Pill {
                            label: "",
                            value: format!("+{}", coins()),
                            icon: rsx! { Coins { class: "size-3.5" } },
                            tone: Tone::Gold,
                            size: Size::Sm,
                        }
                    }
                }
            }
        }
    }
}
