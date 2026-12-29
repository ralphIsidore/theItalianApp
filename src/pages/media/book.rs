//! Media → Books: generate a story from your words, import a .txt or .md book,
//! the book you're reading, your books (all / generated / imported) with how
//! ready you are for each, and the reader.
//! Books live in the app folder; the list comes from SQLite (see library.rs).

use dioxus::prelude::*;
use icons::{BookOpen, ChevronLeft, ChevronRight, Coins, Download, Lock, Mic, Square, Trash2, Volume2, WandSparkles, X};

use super::BookItem;
use crate::app_data::use_app_data;
use crate::components::*;
use crate::library::{self, ImportError};
use crate::models::{loaded_model, use_model, use_story_writer, ModelStatus, StoryJob, StoryRequest};
use crate::state::{use_settings, ModelKind};
use crate::stories::{self, GenreStatus, Length, StoryOptions};
use crate::read_aloud::ReadAloud; // reading a chapter aloud (src/read_aloud.rs)
use crate::{downloads, speech, state, store};

/// Put a number into a translated line such as "{n}%".
fn fill(template: &str, n: u32) -> String {
    template.replace("{n}", &n.to_string())
}

/// Cover colours, picked by the book's place in the list.
const COVERS: [Tone; 6] = [Tone::Blue, Tone::Coral, Tone::Green, Tone::Purple, Tone::Pink, Tone::Gold];

fn kind_label(origin: &str) -> &'static str {
    match origin {
        "generated" => "Generated",
        "remix" => "New story, same words",
        _ => "Imported",
    }
}

/// (label, tone) for a readiness band.
fn band_label(band: &str) -> (&'static str, Tone) {
    match band {
        "locked" => ("Not ready yet", Tone::Gold),
        "stretch" => ("A good challenge", Tone::Blue),
        _ => ("Easy read", Tone::Green),
    }
}

/// "about 40 min" / "about 3 hours"
fn prep_time(theme: &Theme, terms: u32) -> String {
    let minutes = library::prep_minutes(terms);
    if minutes < 60 {
        fill(theme.t("Get ready · about {n} min"), minutes.max(1))
    } else {
        fill(theme.t("Get ready · about {n} hours"), (minutes + 30) / 60)
    }
}

/// The picked files' names and contents (Dioxus 0.7 file API).
async fn picked_files(evt: &FormEvent) -> Vec<(String, Option<Vec<u8>>)> {
    let mut out = Vec::new();
    for file in evt.files() {
        let bytes = file.read_bytes().await.ok().map(|b| b.to_vec());
        out.push((file.name(), bytes));
    }
    out
}

#[component]
pub fn BookPage() -> Element {
    let theme = use_theme();
    let data = use_app_data();
    let mut reading = use_signal(|| None::<String>);
    let mut notice = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let mut generating = use_signal(|| false);
    let mut shelf = use_signal(|| 0usize); // 0 all, 1 generated, 2 imported
    let writer = use_story_writer();
    let job = writer.job;

    // a story finished, maybe while you were on another screen: put it on the
    // shelf, and open it if the Generate card is still open
    let finished_writer = writer.clone();
    use_effect(move || {
        if let StoryJob::Done(id) = job() {
            data.refresh_after_media();
            if *generating.peek() {
                generating.set(false);
                finished_writer.clear();
                reading.set(Some(id));
            }
        }
    });

    if let Some(book_id) = reading() {
        return rsx! {
            BookReader {
                book_id,
                on_close: move |_| {
                    reading.set(None);
                    data.refresh_after_media();
                },
            }
        };
    }

    let books = data.books.read().clone();
    let current = books.iter().find(|b| b.opened && !b.finished).cloned();
    let generated = books.iter().filter(|b| b.origin != "imported").count() as u32;
    let imported = books.len() as u32 - generated;
    let shown: Vec<BookItem> = books
        .iter()
        .filter(|b| match shelf() {
            1 => b.origin != "imported",
            2 => b.origin == "imported",
            _ => true,
        })
        .cloned()
        .collect();
    let shelves = [
        fill(theme.t("All {n}"), books.len() as u32),
        fill(theme.t("Generated {n}"), generated),
        fill(theme.t("Imported {n}"), imported),
    ];

    // the picker hands over the file's bytes; the library saves and indexes them
    let import = move |evt: FormEvent| async move {
        if busy() {
            return; // some pickers fire `change` twice for one pick
        }
        let Some(root) = state::app_data_dir() else { return };
        busy.set(true);
        for (name, bytes) in picked_files(&evt).await {
            let line = match bytes {
                Some(bytes) => match library::import_book(&root, &name, &bytes) {
                    Ok(report) => fill(theme.t("Book added · {n} chapters"), report.chapters),
                    Err(err) => theme.t(err.message()).to_string(),
                },
                None => theme.t(ImportError::Unreadable.message()).to_string(),
            };
            notice.set(Some(line));
        }
        busy.set(false);
        data.refresh_after_media();
    };

    // the story writer is busy or done, and the Generate card is closed
    let writer_banner: Element = match job() {
        _ if generating() => rsx! {},
        StoryJob::Writing => rsx! {
            p { class: format!("text-sm {}", theme.muted()), {theme.t("Writing your story… You can keep using the app.")} }
        },
        StoryJob::Done(id) => {
            // what it added to the Vault
            let news_line = store::read(|c| Ok(crate::vault_news::story_news(c, &id)))
                .flatten()
                .map(|n| crate::vault_news::news_line(&theme, &n))
                .unwrap_or_default();
            let read_writer = writer.clone();
            let close_writer = writer.clone();
            rsx! {
                Card {
                    tone: Tone::Green,
                    variant: CardVariant::Tinted,
                    size: Size::Sm,
                    title: theme.t("Your new story is ready").to_string(),
                    subtitle: news_line,
                    on_dismiss: move |_| close_writer.clear(),
                    Button {
                        label: theme.t("Read it"),
                        icon: rsx! { BookOpen { class: "size-4" } },
                        onclick: move |_| {
                            read_writer.clear();
                            reading.set(Some(id.clone()));
                        },
                    }
                }
            }
        }
        _ => rsx! {},
    };

    let import_button = format!(
        "size-12 shrink-0 rounded-2xl border flex items-center justify-center cursor-pointer {} {} {}",
        theme.surface(),
        theme.line(),
        theme.text()
    );

    rsx! {
        div { class: "flex flex-col gap-4",
            // generate · import
            div { class: "flex gap-2",
                div { class: "flex-1",
                    Button {
                        label: theme.t("Generate"),
                        icon: rsx! { WandSparkles { class: "size-5" } },
                        full_width: true,
                        active: generating(),
                        onclick: move |_| generating.set(!generating()),
                    }
                }
                label {
                    r#for: "book-import",
                    class: import_button,
                    aria_label: theme.t("Import"),
                    title: theme.t("Import"),
                    Download { class: "size-5" }
                }
                input {
                    id: "book-import",
                    r#type: "file",
                    accept: ".txt,.md",
                    class: "hidden",
                    disabled: busy(),
                    onchange: import,
                }
            }

            if busy() {
                p { class: format!("text-sm {}", theme.muted()), {theme.t("Reading the book…")} }
            }

            {writer_banner}

            if generating() {
                GenerateCard {
                    on_close: move |_| generating.set(false),
                    on_created: move |id: String| {
                        generating.set(false);
                        data.refresh_after_media();
                        reading.set(Some(id));
                    },
                }
            }

            if let Some(line) = notice() {
                Card {
                    tone: Tone::Green,
                    variant: CardVariant::Tinted,
                    size: Size::Sm,
                    title: line,
                    on_dismiss: move |_| notice.set(None),
                }
            }

            if let Some(book) = current {
                ContinueCard { book, on_read: move |id: String| reading.set(Some(id)) }
            }

            if books.is_empty() {
                Card {
                    icon: rsx! { BookOpen { class: "size-5" } },
                    title: theme.t("No books yet"),
                    subtitle: theme.t("Import a .txt or .md book to start reading."),
                }
            }

            if !books.is_empty() {
                div { class: "flex gap-4 text-sm font-semibold",
                    for (i , label) in shelves.into_iter().enumerate() {
                        ShelfTab { label, active: shelf() == i, on_pick: move |_| shelf.set(i) }
                    }
                }
            }

            div { class: "flex flex-col gap-2",
                for (i , book) in shown.into_iter().enumerate() {
                    BookRow {
                        book,
                        cover: COVERS[i % COVERS.len()],
                        on_open: move |id: String| reading.set(Some(id)),
                    }
                }
            }
        }
    }
}

/// The book you're reading, with a Read button.
#[component]
fn ContinueCard(book: BookItem, on_read: EventHandler<String>) -> Element {
    let theme = use_theme();
    let kicker = fill(theme.t("Continue · Chapter {n}"), book.position.max(1));
    let known = fill(theme.t("{n}% of words are your keys"), (book.readiness.unwrap_or(0.0) * 100.0).round() as u32);
    let cover = format!(
        "w-20 h-28 shrink-0 rounded-xl p-2 flex items-end font-extrabold text-sm leading-tight text-white {}",
        theme.tone(Tone::Blue).solid
    );
    let box_class = format!("flex gap-3.5 rounded-3xl border p-3.5 {} {}", theme.surface(), theme.line());
    let kicker_class = format!("text-[11px] font-bold tracking-wider uppercase {}", theme.tone(Tone::Green).fg);
    let id = book.id.clone();

    rsx! {
        div { class: box_class,
            div { class: cover, "{book.title}" }
            div { class: "flex-1 flex flex-col gap-1.5 min-w-0",
                span { class: kicker_class, "{kicker}" }
                div { class: "font-semibold text-lg truncate", "{book.title}" }
                div { class: format!("text-xs {}", theme.muted()), "{known}" }
                div { class: "mt-auto",
                    Button {
                        label: theme.t("Read"),
                        size: Size::Sm,
                        onclick: move |_| on_read.call(id.clone()),
                    }
                }
            }
        }
    }
}

/// One book: cover, title, kind, readiness band and (if locked) how long to get ready.
#[component]
fn BookRow(book: BookItem, cover: Tone, on_open: EventHandler<String>) -> Element {
    let theme = use_theme();
    let band = book.band.clone().unwrap_or_else(|| "easy".to_string());
    let (label, tone) = band_label(&band);
    let percent = (book.readiness.unwrap_or(0.0) * 100.0).round() as u32;
    let band_text = format!("{} · {percent}%", theme.t(label));
    let locked = band == "locked";
    let extra = if locked && book.prep_terms > 0 { prep_time(&theme, book.prep_terms) } else { String::new() };
    let id = book.id.clone();

    rsx! {
        ListRow {
            cover: true,
            thumb_tone: cover,
            title: book.title.clone(),
            meta: theme.t(kind_label(&book.origin)),
            onclick: move |_| on_open.call(id.clone()),
            trailing: rsx! {
                div { class: "flex flex-col items-end gap-1",
                    if locked {
                        Pill { label: band_text.clone(), icon: rsx! { Lock { class: "size-3" } }, tone, size: Size::Sm }
                    } else {
                        Pill { label: band_text.clone(), tone, size: Size::Sm }
                    }
                    if !extra.is_empty() {
                        span { class: format!("text-xs {}", theme.muted()), "{extra}" }
                    }
                }
            },
        }
    }
}

/// One shelf label above the list: "All 6", underlined when chosen.
#[component]
fn ShelfTab(label: String, active: bool, on_pick: EventHandler<()>) -> Element {
    let theme = use_theme();
    let class = if active {
        format!("pb-1 border-b-2 {} {}", theme.text(), theme.tone(Tone::Green).border)
    } else {
        format!("pb-1 border-b-2 border-transparent {}", theme.muted())
    };
    rsx! {
        button { class: class, onclick: move |_| on_pick.call(()), "{label}" }
    }
}

/// A small choice chip; filled when chosen, dimmed when it can't be picked yet.
#[component]
fn Chip(label: String, selected: bool, #[props(default)] disabled: bool, on_pick: EventHandler<()>) -> Element {
    let theme = use_theme();
    let class = if selected {
        format!("h-9 px-3 rounded-full text-xs font-bold {}", theme.tone(Tone::Green).solid)
    } else if disabled {
        format!("h-9 px-3 rounded-full text-xs font-semibold border opacity-50 {} {}", theme.line(), theme.muted())
    } else {
        format!("h-9 px-3 rounded-full text-xs font-semibold border {} {}", theme.line(), theme.muted())
    };
    rsx! {
        button { class: class, disabled: disabled, onclick: move |_| on_pick.call(()), "{label}" }
    }
}

/// Generate a story with the Stories model: a genre, only your words or a few
/// new ones, short or longer, and a place. The model can only use words you're
/// allowed to read; each story is checked again before it's saved.
#[component]
fn GenerateCard(on_close: EventHandler<()>, on_created: EventHandler<String>) -> Element {
    let theme = use_theme();
    // opening this card loads the Stories model (one model in memory at a time)
    let status = use_model(ModelKind::Stories);
    // stories are written app-wide, so leaving this page doesn't stop one
    let writer = use_story_writer();
    let job = writer.job;
    let settings = use_settings();
    let mut genre = use_signal(|| "everyday".to_string());
    let mut new_words = use_signal(|| 0usize);
    let mut longer = use_signal(|| false);
    let mut topic = use_signal(|| None::<String>);
    let mut error = use_signal(|| None::<String>); // only for the pattern stories
    // what this story cost (shop.rs); handed back if the writer fails
    let mut story_paid = use_signal(|| 0u32);
    use_effect(move || match job() {
        StoryJob::Failed(_) if *story_paid.peek() > 0 => {
            crate::shop::refund(crate::shop::Item::Story, *story_paid.peek());
            story_paid.set(0);
        }
        StoryJob::Done(_) => story_paid.set(0),
        _ => {}
    });
    let writing = matches!(job(), StoryJob::Writing);
    let topics = use_hook(|| store::read(stories::topics).unwrap_or_default());
    let genres = use_hook(|| store::read(stories::genres).unwrap_or_else(stories::all_genres_open));

    let ready = matches!(status(), ModelStatus::Ready(ModelKind::Stories));
    // which model is writing (the file really in memory)
    let writer_name: Option<String> = match loaded_model() {
        Some((ModelKind::Stories, id)) if ready => Some(
            format!(
                "{} {}",
                theme.t("Writing with"),
                downloads::model_file(ModelKind::Stories, &id).map(|f| f.source.to_string()).unwrap_or(id)
            ),
        ),
        _ => None,
    };
    let status_line: Option<String> = match status() {
        ModelStatus::Ready(ModelKind::Stories) => None,
        ModelStatus::Loading(ModelKind::Stories) => Some(theme.t("Getting the story writer ready…").to_string()),
        // this build has no story writer yet (llama.cpp is parked): no file would help
        ModelStatus::Failed(ModelKind::Stories, e) if e.contains("isn't built in") => {
            Some(theme.t("The story writer isn't in this version of the app yet.").to_string())
        }
        // not downloaded or turned off: the "Get the story writer" button says it
        _ => None,
    };
    // already on its way (the first-launch setup or Settings): show progress, not "Get it"
    let dl_state = crate::downloads::use_download()();
    let downloading = match &dl_state {
        crate::downloads::DownloadState::Running { kind: ModelKind::Stories, done, total, .. } => {
            Some(format!("{} {}", theme.t("Downloading the story writer…"), crate::downloads::progress_label(*done, *total)))
        }
        _ => None,
    };
    let needs_writer = downloading.is_none()
        && !matches!(status(), ModelStatus::Failed(ModelKind::Stories, ref e) if e.contains("isn't built in"))
        && (matches!(status(), ModelStatus::Failed(ModelKind::Stories, _))
            || downloads::needs_download(ModelKind::Stories, &settings.read().models.stories));

    let options = move || StoryOptions {
        new_words: new_words(),
        length: if longer() { Length::Longer } else { Length::Short },
        topic: topic(),
        seed: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(1),
    };

    // the model writes in the background (models.rs): up to three tries,
    // each checked word by word; the Books page opens the story when it's done
    let start_writer = writer.clone();
    let mut create = move |_: ()| {
        let Some(root) = state::app_data_dir() else { return };
        error.set(None);
        start_writer.start(StoryRequest {
            genre: genre(),
            options: options(),
            settings: settings.read().models.stories.clone(),
            root,
        });
    };

    // what went wrong last time, in your language
    let (failure_line, draft) = match job() {
        StoryJob::Failed(f) => {
            let mut line = if f.translate { theme.t(&f.message).to_string() } else { f.message.clone() };
            if let Some(no) = &f.why {
                line = if no.words.is_empty() {
                    format!("{line} ({})", theme.t(no.reason))
                } else {
                    format!("{line} ({}: {})", theme.t(no.reason), no.words.join(", "))
                };
            }
            (Some(line), f.draft.clone())
        }
        _ => (None, None),
    };
    let error_line = error().or(failure_line);

    // without the model: a plain story from sentence patterns
    let simple = move |_: MouseEvent| {
        let Some(root) = state::app_data_dir() else { return };
        match stories::create_story(&root, &options()) {
            Ok(id) => on_created.call(id),
            Err(err) => error.set(Some(theme.t(err.message()).to_string())),
        }
    };

    let box_class = format!(
        "rounded-3xl border p-4 flex flex-col gap-3 {} {}",
        theme.surface(),
        theme.tone(Tone::Green).border
    );
    let label_class = format!("text-[11px] font-bold tracking-wider uppercase {}", theme.muted());
    let create_label = if writing { theme.t("Writing your story…") } else { theme.t("Create story") };

    rsx! {
        div { class: box_class,
            div { class: "flex items-center gap-2",
                span { class: theme.tone(Tone::Green).fg, WandSparkles { class: "size-5" } }
                h2 { class: "font-bold flex-1", {theme.t("Generate a story")} }
                Button {
                    icon: rsx! { X { class: "size-4" } },
                    variant: ButtonVariant::Ghost,
                    size: Size::Sm,
                    round: true,
                    aria_label: theme.t("Close"),
                    onclick: move |_| on_close.call(()),
                }
            }

            span { class: label_class.clone(), {theme.t("Kind of story")} }
            div { class: "flex flex-wrap gap-2",
                for g in genres.iter().cloned() {
                    GenreChip { status: g, selected: genre(), on_pick: move |id: String| genre.set(id) }
                }
            }

            div { class: "flex flex-wrap gap-2",
                Chip { label: theme.t("Only my keys"), selected: new_words() == 0, on_pick: move |_| new_words.set(0) }
                Chip { label: theme.t("+5 new words"), selected: new_words() == 5, on_pick: move |_| new_words.set(5) }
                Chip { label: theme.t("Short"), selected: !longer(), on_pick: move |_| longer.set(false) }
                Chip { label: theme.t("Longer"), selected: longer(), on_pick: move |_| longer.set(true) }
            }
            if !topics.is_empty() {
                span { class: label_class.clone(), {theme.t("Where")} }
                div { class: "flex flex-wrap gap-2",
                    Chip { label: theme.t("Anywhere"), selected: topic().is_none(), on_pick: move |_| topic.set(None) }
                    for (id , name) in topics.iter().cloned() {
                        Chip {
                            label: name,
                            selected: topic().as_deref() == Some(id.as_str()),
                            on_pick: move |_| topic.set(Some(id.clone())),
                        }
                    }
                }
            }

            if let Some(name) = writer_name {
                p { class: format!("text-xs {}", theme.muted()), "{name}" }
            }
            if let Some(line) = status_line {
                p { class: format!("text-xs whitespace-pre-wrap break-all {}", theme.muted()), "{line}" }
            }
            if let Some(line) = downloading {
                p { class: format!("text-xs {}", theme.muted()), "{line}" }
            }
            if needs_writer {
                Card {
                    tone: Tone::Green,
                    icon: rsx! { WandSparkles { class: "size-5" } },
                    kicker: theme.t("One quick step"),
                    title: theme.t("Get the story writer"),
                    subtitle: theme.t("Writing stories needs a free download. It runs on your phone, so it works offline. You only do this once."),
                    action_label: theme.t("Get it"),
                    on_action: move |_| crate::downloads::open_settings_at(ModelKind::Stories),
                }
            }
            if let Some(line) = error_line {
                p { class: format!("text-sm {}", theme.tone(Tone::Coral).fg), "{line}" }
            }
            if let Some(text) = draft {
                details { class: format!("text-xs {}", theme.muted()),
                    summary { {theme.t("What it wrote")} }
                    p { class: "whitespace-pre-wrap mt-1", "{text}" }
                }
            }
            if ready && writing {
                Button {
                    label: create_label,
                    icon: rsx! { WandSparkles { class: "size-4" } },
                    full_width: true,
                    loading: true,
                    disabled: true,
                }
            } else if ready {
                // stories cost coins, at a living price (shop.rs)
                crate::shop::PayButton {
                    item: crate::shop::Item::Story,
                    label: create_label,
                    tone: Tone::Purple,
                    on_paid: move |paid: u32| {
                        story_paid.set(paid);
                        create(());
                    },
                }
            } else {
                Button {
                    label: theme.t("Write a simple one for now"),
                    variant: ButtonVariant::Outline,
                    full_width: true,
                    onclick: simple,
                }
            }
        }
    }
}

/// A genre chip: picked, open, or showing how many words it still needs.
#[component]
fn GenreChip(status: GenreStatus, selected: String, on_pick: EventHandler<String>) -> Element {
    let theme = use_theme();
    let label = if status.open {
        theme.t(status.name).to_string()
    } else {
        format!("{} · {}", theme.t(status.name), theme.t("{n} more words").replace("{n}", &status.missing.to_string()))
    };
    let id = status.id.clone();
    rsx! {
        Chip {
            label,
            selected: status.open && selected == status.id,
            disabled: !status.open,
            on_pick: move |_| on_pick.call(id.clone()),
        }
    }
}

// ─── Reader ────────────────────────────────────────────────────────────────

/// A full-screen reader: one chapter at a time, remembers where you are.
#[component]
fn BookReader(book_id: String, on_close: EventHandler<()>) -> Element {
    let theme = use_theme();
    let data = use_app_data();
    let root = use_hook(state::app_data_dir);
    let id = book_id.clone();
    let contents = use_hook(move || store::read(|c| library::chapters(c, &id)).unwrap_or_default());
    let id = book_id.clone();
    let mut chapter = use_signal(move || store::write(|tx| library::open_book(tx, &id)).unwrap_or(1));
    let mut confirm_delete = use_signal(|| false);
    // listening to the chapter, reading it aloud, and coins earned while reading
    let mut listening = use_signal(|| false);
    let mut aloud = use_signal(|| false);
    let mut earned = use_signal(|| 0u32);

    let title = data
        .books
        .read()
        .iter()
        .find(|b| b.id == book_id)
        .map(|b| b.title.clone())
        .unwrap_or_default();
    let last = contents.last().map(|c| c.number).unwrap_or(1);
    let current = contents
        .iter()
        .find(|c| c.number == chapter())
        .or(contents.first())
        .cloned();

    // read the chapter file; this runs again whenever `chapter` changes
    let body = match (&root, &current) {
        (Some(root), Some(ch)) => store::read(|c| Ok(library::chapter_text(c, root, &ch.id))).flatten(),
        _ => None,
    };

    let chapter_body = body.clone().unwrap_or_default();
    let paragraphs: Vec<String> = body
        .unwrap_or_default()
        .split("\n\n")
        .map(|p| p.trim().trim_start_matches('#').trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();

    let number = current.as_ref().map(|c| c.number).unwrap_or(1);
    let heading = current
        .as_ref()
        .and_then(|c| c.title.clone())
        .unwrap_or_else(|| fill(theme.t("Chapter {n}"), number));
    let kicker = format!("{} · {}/{}", title, number, last);

    let id_prev = book_id.clone();
    let id_next = book_id.clone();
    let id_del = book_id.clone();
    let current_id = current.as_ref().map(|c| c.id.clone()).unwrap_or_default();
    let at_end = number >= last;
    let next_label = if at_end { theme.t("Finish book") } else { theme.t("Next chapter") };
    let delete_label = if confirm_delete() { theme.t("Tap again to delete") } else { theme.t("Delete book") };
    let delete_tone = if confirm_delete() { Tone::Coral } else { Tone::Neutral };

    // Listen: the narrator reads the chapter. No coins for this or for
    // finishing a chapter: coins come from reading it aloud (ReadAloud)
    let listen_text = paragraphs.join("\n");
    let listen = move |_: MouseEvent| {
        if listening() {
            speech::stop();
            listening.set(false);
        } else {
            speech::say(&listen_text);
            listening.set(true);
        }
    };
    let listen_label = if listening() { theme.t("Stop") } else { theme.t("Listen") };
    let listen_icon = if listening() { rsx! { Square { class: "size-4" } } } else { rsx! { Volume2 { class: "size-4" } } };
    let aloud_chapter = current_id.clone();
    let aloud_text = chapter_body.clone();
    let earned_now = earned();

    if aloud() {
        return rsx! {
            ReadAloud {
                chapter_id: aloud_chapter,
                text: aloud_text,
                on_close: move |coins: u32| {
                    earned.set(earned() + coins);
                    aloud.set(false);
                    data.refresh_after_practice();
                },
            }
        };
    }

    rsx! {
        div { class: format!("fixed inset-0 z-50 overflow-y-auto {} {}", theme.bg(), theme.text()),
            ScreenHeader {
                title: heading,
                kicker,
                size: Size::Sm,
                sticky: true,
                on_back: move |_| {
                    speech::stop();
                    on_close.call(());
                },
            }
            // listen, or read it aloud yourself (coins for both)
            div { class: "px-5 pt-2 flex items-center gap-2 max-w-prose mx-auto",
                Button {
                    label: listen_label,
                    icon: listen_icon,
                    variant: ButtonVariant::Outline,
                    tone: Tone::Blue,
                    size: Size::Sm,
                    onclick: listen,
                }
                Button {
                    label: theme.t("Read it aloud"),
                    icon: rsx! { Mic { class: "size-4" } },
                    variant: ButtonVariant::Outline,
                    tone: Tone::Green,
                    size: Size::Sm,
                    onclick: move |_| {
                        speech::stop();
                        listening.set(false);
                        aloud.set(true);
                    },
                }
                if earned_now > 0 {
                    Pill { label: "", value: format!("+{earned_now}"), icon: rsx! { Coins { class: "size-3.5" } }, tone: Tone::Gold, size: Size::Sm }
                }
            }
            article { class: "px-5 pt-2 pb-10 flex flex-col gap-4 max-w-prose mx-auto",
                if paragraphs.is_empty() {
                    p { class: theme.muted(), {theme.t("This chapter couldn't be opened.")} }
                }
                for para in paragraphs {
                    p { class: "text-lg leading-relaxed", "{para}" }
                }
            }
            div { class: "px-5 pb-28 flex flex-col gap-3 max-w-prose mx-auto",
                div { class: "flex gap-2",
                    if number > 1 {
                        Button {
                            label: theme.t("Previous"),
                            icon: rsx! { ChevronLeft { class: "size-4" } },
                            variant: ButtonVariant::Outline,
                            onclick: move |_| {
                                let n = number - 1;
                                store::write(|tx| library::set_chapter(tx, &id_prev, n));
                                speech::stop();
                                listening.set(false);
                                chapter.set(n);
                            },
                        }
                    }
                    div { class: "flex-1",
                        Button {
                            label: next_label,
                            icon: rsx! { ChevronRight { class: "size-4" } },
                            full_width: true,
                            onclick: move |_| {
                                let done = current_id.clone();
                                speech::stop();
                                listening.set(false);
                                store::write(|tx| library::finish_chapter(tx, &done));
                                if at_end {
                                    on_close.call(());
                                } else {
                                    let n = number + 1;
                                    store::write(|tx| library::set_chapter(tx, &id_next, n));
                                    chapter.set(n);
                                }
                            },
                        }
                    }
                }
                Button {
                    label: delete_label,
                    icon: rsx! { Trash2 { class: "size-4" } },
                    variant: ButtonVariant::Ghost,
                    tone: delete_tone,
                    onclick: move |_| {
                        if !confirm_delete() {
                            confirm_delete.set(true);
                            return;
                        }
                        if let Some(root) = state::app_data_dir() {
                            store::write(|tx| library::delete_book(tx, &root, &id_del));
                        }
                        on_close.call(());
                    },
                }
            }
        }
    }
}
