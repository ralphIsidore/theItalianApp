//! Media → Video → Stream: a real browser over the top of the screen, and
//! below it the Italian words as they're heard.
//!
//! * The browser is Android's own (Kotlin, ItalianBrowser): address bar,
//!   back, reload, close. Sites work as they do in a browser, sign-ins too.
//!   A site that asks "are you a robot?" shows you its page: the app never
//!   answers those itself.
//! * First watch: Whisper writes down what's said quietly in the background
//!   (no late subtitles to get in the way). The page with the video becomes
//!   an episode in your Library, with its words and score.
//! * Watching it again: those subtitles show in step with the video, and
//!   the parts already written aren't listened to again.
//! * Watch time works like your own videos: free minutes, spare minutes,
//!   coins.
//! * Protected videos come through silent, and players inside another
//!   site's frame can't be heard yet: the page says so.
//! Logic: stream.rs. Asterisk: legal and store check before selling.

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;
use icons::{ChevronLeft, Download, Ear, TvMinimalPlay};
use rusqlite::{params, OptionalExtension};

use crate::android_bridge as bridge;
use crate::app_data::use_app_data;
use crate::components::*;
use crate::state::{use_settings, ModelKind};
use crate::store;
use crate::stream::{self, Event, Gather, HeardTimes, Job, Worker};
use crate::videos::{self, Cue, EpisodeReport};

/// Open Stream from anywhere in Video: Some("") for where you left off, or
/// Some(address) for that page.
pub static STREAM_OPEN: GlobalSignal<Option<String>> = Signal::global(|| None);

const LAST_URL: &str = "stream_last_url";

fn last_url() -> String {
    store::read(|c| c.query_row("SELECT value FROM meta WHERE key = ?1", params![LAST_URL], |r| r.get::<_, String>(0)).optional())
        .flatten()
        .filter(|u| u.starts_with("http"))
        .unwrap_or_else(|| stream::HOME.to_string())
}

fn remember_url(url: &str) {
    if !url.starts_with("http") {
        return;
    }
    store::write(|tx| {
        tx.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![LAST_URL, url],
        )
    });
}

fn report_for(id: &Option<String>) -> EpisodeReport {
    id.as_ref().and_then(|id| store::read(|c| videos::report(c, id))).unwrap_or_default()
}

#[component]
pub fn StreamPage(start: String, on_close: EventHandler<()>) -> Element {
    let theme = use_theme();
    let data = use_app_data();
    let settings = use_settings();
    let model_id = settings.read().models.get(ModelKind::Transcription).model_id.clone();

    let mut status = use_signal(String::new);
    // how much of the screen the browser takes right now (its ⤢ button changes it)
    let mut browser_pct = use_signal(|| stream::BROWSER_PERCENT);
    // the player frame the video plays in, when the app can't reach inside it
    let mut player_frame = use_signal(|| None::<String>);
    let mut page_url = use_signal(String::new);
    let mut page_title = use_signal(String::new);
    let mut at_sec = use_signal(|| 0.0f64);
    let mut playing = use_signal(|| false);
    let mut episode = use_signal(|| None::<String>);
    let mut episode_key = use_signal(String::new);
    // the episode's subtitles (from earlier watches and this one), and the
    // lines counted as heard this watch
    let mut cues = use_signal(Vec::<Cue>::new);
    let mut heard_times = use_signal(HeardTimes::default);
    let mut pending = use_signal(String::new);
    let mut now_ms = use_signal(|| 0u32);
    let mut written = use_signal(|| 0usize);
    let mut report = use_signal(EpisodeReport::default);
    let mut heard_samples = use_signal(|| 0usize);
    let mut skipped = use_signal(|| 0u32);
    let mut problem = use_signal(|| None::<String>);
    let mut note = use_signal(|| None::<String>);
    let mut watch = use_signal(crate::shop::WatchState::default);
    let mut gate = use_signal(|| None::<(u32, u32)>);

    let has_model = crate::transcribe::model_ready(&model_id).is_some();
    let worker: Rc<Option<Worker>> = use_hook(move || Rc::new(crate::transcribe::model_ready(&model_id).map(Worker::start)));
    let gather: Rc<RefCell<Gather>> = use_hook(|| Rc::new(RefCell::new(Gather::default())));

    // open the browser
    let hint = theme.t("Search or type a web address").to_string();
    use_hook(move || {
        let url = if start.trim().is_empty() { last_url() } else { start.clone() };
        if let Err(e) = bridge::browser_open(&url, stream::BROWSER_PERCENT, &hint) {
            problem.set(Some(e));
        }
    });

    // leaving the page, whichever way: close the browser
    use_drop(move || {
        bridge::browser_close();
        data.refresh_after_media();
    });
    // leaving with the back button or the browser's ✕: save this watch's score
    let mut finish = move || {
        if let Some(id) = episode.peek().clone() {
            videos::record_heard(&id, &std::mem::take(&mut *pending.write()));
            if *heard_samples.peek() > 0 {
                videos::save_score(&id);
            }
        }
        on_close.call(());
    };

    // four times a second: the browser's news, its sound, and Whisper's lines
    let loop_worker = worker.clone();
    let loop_gather = gather.clone();
    use_hook(move || {
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<()>();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if tx.unbounded_send(()).is_err() {
                break;
            }
        });
        spawn(async move {
            use futures_util::StreamExt;
            // the episode for the page now playing, made the first time it's needed
            let mut ensure_episode = move || -> Option<String> {
                if let Some(id) = episode.peek().clone() {
                    return Some(id);
                }
                let url = page_url.peek().clone();
                if url.is_empty() {
                    return None;
                }
                let id = stream::episode_for(&url, &page_title.peek())?;
                watch.set(crate::shop::watch_state(&id));
                report.set(report_for(&Some(id.clone())));
                cues.set(stream::timed_cues(&id));
                heard_times.set(HeardTimes::default());
                episode.set(Some(id.clone()));
                Some(id)
            };
            let mut time_ticks = 0u32;
            // hand a piece to Whisper, unless that part of the video is already written
            let send = |worker: &Option<Worker>, id: &str, piece: Option<(u32, Vec<f32>)>, mut skipped: Signal<u32>, cues: Signal<Vec<Cue>>| {
                if let (Some(w), Some((base_ms, samples))) = (worker, piece) {
                    let len_ms = (samples.len() as u64 * 1000 / crate::transcribe::SAMPLE_RATE as u64) as u32;
                    if stream::covered(&cues.peek(), base_ms, base_ms + len_ms) {
                        return;
                    }
                    if !w.send(Job { episode: id.to_string(), base_ms, samples }) {
                        *skipped.write() += 1;
                    }
                }
            };

            while rx.next().await.is_some() {
                // what the browser says
                while let Some(raw) = bridge::browser_event() {
                    let Some(ev) = stream::parse_event(&raw) else { continue };
                    match ev {
                        Event::Url(url) => {
                            if *page_url.peek() == url {
                                continue;
                            }
                            remember_url(&url);
                            page_url.set(url.clone());
                            let key = stream::episode_key(&url);
                            if *episode_key.peek() != key {
                                // a new page: finish the last episode
                                if let Some(old) = episode.peek().clone() {
                                    let rest = loop_gather.borrow_mut().cut(stream::MIN_SAMPLES);
                                    send(&loop_worker, &old, rest, skipped, cues);
                                    videos::record_heard(&old, &std::mem::take(&mut *pending.write()));
                                    if *heard_samples.peek() > 0 {
                                        videos::save_score(&old);
                                    }
                                }
                                *loop_gather.borrow_mut() = Gather::default();
                                episode_key.set(key);
                                episode.set(None);
                                cues.set(Vec::new());
                                heard_times.set(HeardTimes::default());
                                written.set(0);
                                report.set(EpisodeReport::default());
                                heard_samples.set(0);
                                gate.set(None);
                                player_frame.set(None);
                                status.set(String::new());
                            }
                        }
                        Event::Title(t) => {
                            if let Some(id) = episode.peek().clone() {
                                stream::name_episode(&id, &t);
                            }
                            page_title.set(t);
                        }
                        Event::Status(s) => {
                            if *status.peek() != s {
                                status.set(s);
                            }
                        }
                        Event::Time { at, length, playing: now_playing } => {
                            at_sec.set(at);
                            let ms = (at * 1000.0) as u32;
                            if *now_ms.peek() != ms {
                                now_ms.set(ms);
                            }
                            // subtitle lines that went by: words you heard
                            if let Some(id) = episode.peek().clone() {
                                let text = heard_times.write().take_new(&cues.peek(), ms);
                                if !text.is_empty() {
                                    let mut p = pending.write();
                                    p.push('\n');
                                    p.push_str(&text);
                                }
                                time_ticks += 1;
                                // about every 10 seconds: save them
                                if time_ticks % 10 == 0 && !pending.peek().trim().is_empty() {
                                    videos::record_heard(&id, &std::mem::take(&mut *pending.write()));
                                    report.set(report_for(&Some(id)));
                                }
                            }
                            if *playing.peek() != now_playing {
                                playing.set(now_playing);
                            }
                            if !now_playing {
                                continue;
                            }
                            let Some(id) = ensure_episode() else { continue };
                            // watch time: same rules as your own videos
                            if gate.peek().is_some() {
                                bridge::browser_eval(stream::PAUSE_JS);
                                continue;
                            }
                            let minute = (at / 60.0) as u32;
                            let total = stream::total_minutes(at, length);
                            let locked = {
                                let w = watch.peek();
                                !w.owned && minute < total && !w.unlocked.contains(&minute)
                            };
                            if locked {
                                let use_bag = crate::shop::spare_minutes_auto() && watch.peek().bag > 0;
                                let auto = use_bag && crate::shop::unlock(&id, minute, total, 10, crate::shop::PayWith::Bag).is_ok();
                                watch.set(crate::shop::watch_state(&id));
                                if !auto || !watch.peek().unlocked.contains(&minute) {
                                    bridge::browser_eval(stream::PAUSE_JS);
                                    gate.set(Some((minute, total)));
                                }
                            }
                        }
                        Event::Size(p) => browser_pct.set(p),
                        Event::Frame(src) => {
                            if player_frame.peek().as_deref() != Some(src.as_str()) {
                                player_frame.set(Some(src));
                            }
                        }
                        Event::Close => {
                            finish();
                            return;
                        }
                    }
                }

                // the sound
                match bridge::browser_take_audio() {
                    Some(pcm) if gate.peek().is_none() => {
                        let Some(id) = ensure_episode() else { continue };
                        *heard_samples.write() += pcm.len();
                        let took_ms = (pcm.len() as u64 * 1000 / crate::transcribe::SAMPLE_RATE as u64) as u32;
                        let at_ms = ((*at_sec.peek() * 1000.0) as u32).saturating_sub(took_ms);
                        let piece = loop_gather.borrow_mut().add(&pcm, at_ms);
                        send(&loop_worker, &id, piece, skipped, cues);
                    }
                    Some(_) => {}
                    None => {
                        let piece = loop_gather.borrow_mut().idle();
                        if let Some(id) = episode.peek().clone() {
                            send(&loop_worker, &id, piece, skipped, cues);
                        }
                    }
                }

                // Whisper's lines
                if let Some(w) = loop_worker.as_ref() {
                    while let Some(h) = w.take() {
                        match h.lines {
                            Ok(found) => {
                                // saved quietly as subtitles for next time (and counted as heard now)
                                let added = stream::save_heard(&h.episode, h.base_ms, &found);
                                if episode.peek().as_deref() == Some(h.episode.as_str()) && !added.is_empty() {
                                    {
                                        let mut ht = heard_times.write();
                                        for c in &added {
                                            ht.0.insert(c.start_ms);
                                        }
                                    }
                                    *written.write() += added.len();
                                    cues.set(stream::timed_cues(&h.episode));
                                    report.set(report_for(&Some(h.episode.clone())));
                                }
                            }
                            Err(e) => problem.set(Some(e)),
                        }
                    }
                }
            }
        });
    });

    let mut close = move |_: ()| finish();
    let listening_min = heard_samples() / (crate::transcribe::SAMPLE_RATE as usize * 60);
    let thinking = worker.as_ref().as_ref().is_some_and(|w| w.working());
    let (status_title, status_tone, status_sub): (String, Tone, Option<String>) = match status().as_str() {
        _ if !has_model => (
            theme.t("Whisper isn't on your phone yet").to_string(),
            Tone::Gold,
            Some(theme.t("Download it in Settings → AI models → Transcription, and the app can listen along.").to_string()),
        ),
        "silent" => (
            theme.t("This video's sound is protected").to_string(),
            Tone::Coral,
            Some(theme.t("You can watch it, but the app can't hear it, so no words are written down.").to_string()),
        ),
        "blocked" => (
            theme.t("This site doesn't let the app listen").to_string(),
            Tone::Coral,
            Some(theme.t("You can still watch. Try another site for listening along.").to_string()),
        ),
        "failed" => (theme.t("The browser didn't open").to_string(), Tone::Coral, None),
        "listening" | "playing" if playing() => (theme.t("Listening along").to_string(), Tone::Green, None),
        "paused" => (theme.t("Paused").to_string(), Tone::Neutral, None),
        _ if playing() => (theme.t("Listening along").to_string(), Tone::Green, None),
        "inframe" => (
            theme.t("The video plays inside another site's player").to_string(),
            Tone::Gold,
            Some(theme.t("Open the player on its own, and the app can listen.").to_string()),
        ),
        _ => (
            theme.t("Find an Italian video and press play").to_string(),
            Tone::Purple,
            Some(theme.t("The first time, the words are written down in the background. Watch it again for subtitles.").to_string()),
        ),
    };
    let status_icon = if has_model { rsx! { Ear { class: "size-5" } } } else { rsx! { Download { class: "size-5" } } };
    let meter = {
        let w = watch.read();
        let from = (at_sec() / 60.0) as u32;
        let ahead = (from..from + 600).take_while(|m| w.unlocked.contains(m)).count();
        if w.owned {
            theme.t("Listened along {m} min · yours: watch it any time").replace("{m}", &listening_min.to_string())
        } else {
            theme
                .t("Listened along {m} min · {n} min unlocked ahead · {b} spare")
                .replace("{m}", &listening_min.to_string())
                .replace("{n}", &ahead.to_string())
                .replace("{b}", &w.bag.to_string())
        }
    };
    let skipped_line = (skipped() > 0).then(|| theme.t("Whisper fell behind and skipped {n} short parts").replace("{n}", &skipped().to_string()));
    // the subtitle line for where the video is (written on an earlier watch)
    let (line_now, line_before): (Option<String>, Option<String>) = {
        let c = cues.read();
        let ms = now_ms();
        match videos::cue_at(&c, ms) {
            Some(i) => (Some(c[i].text.clone()), i.checked_sub(1).map(|j| c[j].text.clone())),
            None => (None, c.iter().rev().find(|x| x.end_ms <= ms && x.end_ms + 8000 > ms).map(|x| x.text.clone())),
        }
    };
    let has_subs = !cues.read().is_empty();
    let first_watch_line = theme.t("{n} lines written down so far").replace("{n}", &written().to_string());
    let has_words = !report.read().words.is_empty();
    let add_id = episode();
    let add_words = move |_: MouseEvent| {
        if let Some(id) = &add_id {
            let n = videos::add_new_words(id);
            note.set(Some(theme.t("{n} new words are up next in your Vault.").replace("{n}", &n.to_string())));
            crate::sfx::play(crate::sfx::Cue::Coins);
        }
    };
    let gate_id = episode().unwrap_or_default();
    let title = if page_title().is_empty() { theme.t("Stream").to_string() } else { stream::clean_title(&page_title()) };

    rsx! {
        div { class: format!("fixed inset-0 z-50 overflow-y-auto {} {}", theme.bg(), theme.text()),
            // the browser sits over this space
            div { style: format!("height: {}vh", browser_pct()) }
            div { class: "px-4 pt-3 pb-28 flex flex-col gap-3",
                div { class: "flex items-center gap-2",
                    button {
                        class: format!("flex items-center gap-1 text-sm font-semibold {}", theme.muted()),
                        onclick: move |_| close(()),
                        ChevronLeft { class: "size-4" }
                        {theme.t("Library")}
                    }
                    p { class: "flex-1 text-right text-xs font-bold tracking-widest uppercase text-purple-400 truncate",
                        TvMinimalPlay { class: "size-4 inline mr-1" }
                        "{title}"
                    }
                }

                if let Some((m , t)) = gate() {
                    div { class: "relative h-72 rounded-2xl overflow-hidden",
                        crate::shop::WatchGate {
                            video_id: gate_id,
                            minute: m,
                            total: t,
                            on_unlocked: move |_| {
                                if let Some(id) = episode.peek().clone() {
                                    watch.set(crate::shop::watch_state(&id));
                                }
                                gate.set(None);
                                bridge::browser_eval(stream::PLAY_JS);
                            },
                        }
                    }
                }

                if let Some(p) = problem() {
                    Card {
                        tone: Tone::Coral,
                        variant: CardVariant::Tinted,
                        size: Size::Sm,
                        title: p,
                        on_dismiss: move |_| problem.set(None),
                    }
                }
                if let Some(n) = note() {
                    Card {
                        tone: Tone::Green,
                        variant: CardVariant::Tinted,
                        size: Size::Sm,
                        title: n,
                        on_dismiss: move |_| note.set(None),
                    }
                }

                Card {
                    tone: status_tone,
                    variant: CardVariant::Tinted,
                    size: Size::Sm,
                    icon: status_icon,
                    title: status_title,
                    subtitle: status_sub,
                }

                if status() == "inframe" && !playing() {
                    if let Some(src) = player_frame() {
                        Button {
                            label: theme.t("Open the player on its own"),
                            icon: rsx! { TvMinimalPlay { class: "size-4" } },
                            tone: Tone::Gold,
                            full_width: true,
                            onclick: move |_| {
                                let hint = theme.t("Search or type a web address").to_string();
                                let _ = bridge::browser_open(&src, *browser_pct.peek(), &hint);
                            },
                        }
                    }
                }

                // subtitles in step with the video (from earlier watches);
                // the first time, the words are only written down
                div { class: format!("flex flex-col gap-1.5 rounded-2xl p-4 border min-h-28 justify-center {} {}", theme.surface(), theme.line()),
                    if has_subs {
                        if let Some(before) = line_before {
                            p { class: format!("text-sm {}", theme.muted()), "{before}" }
                        }
                        if let Some(line) = line_now {
                            p { class: "text-lg font-bold leading-snug", "{line}" }
                        }
                    } else {
                        p { class: "text-sm font-semibold", {theme.t("First watch: just enjoy it.")} }
                        p { class: format!("text-xs {}", theme.muted()),
                            {theme.t("The words are written down quietly in the background. Watch it again and the subtitles show in step with the video.")}
                        }
                    }
                    if written() > 0 {
                        p { class: format!("text-xs {}", theme.muted()), "{first_watch_line}" }
                    }
                    if thinking {
                        p { class: "text-xs text-purple-400 animate-pulse", {theme.t("Whisper is listening…")} }
                    }
                }
                p { class: format!("text-xs text-center {}", theme.muted()), "{meter}" }
                if let Some(s) = skipped_line {
                    p { class: format!("text-xs text-center {}", theme.muted()), "{s}" }
                }

                if has_words {
                    super::EpisodeWords { report: report(), is_file: true, on_add: add_words }
                }
            }
        }
    }
}
