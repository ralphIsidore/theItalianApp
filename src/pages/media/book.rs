//! Media → Books: generate (soon), import a .txt or .md book, the book you're
//! reading, your books with how ready you are for each, and the reader.
//! Books live in the app folder; the list comes from SQLite (see library.rs).

use dioxus::prelude::*;
use icons::{BookOpen, ChevronLeft, ChevronRight, Download, Lock, Trash2, WandSparkles};

use super::BookItem;
use crate::app_data::use_app_data;
use crate::components::*;
use crate::library::{self, ImportError};
use crate::{state, store};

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

/// The picked files' names and contents (Dioxus 0.6 file API).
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
                        icon: rsx! {
                            WandSparkles { class: "size-5" }
                        },
                        full_width: true,
                        onclick: move |_| notice.set(Some(theme.t("Story generation is coming soon.").to_string())),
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
                ContinueCard {
                    book,
                    on_read: move |id: String| reading.set(Some(id)),
                }
            }

            if books.is_empty() {
                Card {
                    icon: rsx! {
                        BookOpen { class: "size-5" }
                    },
                    title: theme.t("No books yet"),
                    subtitle: theme.t("Import a .txt or .md book to start reading."),
                }
            }

            div { class: "flex flex-col gap-2",
                for (i , book) in books.into_iter().enumerate() {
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
                        Pill {
                            label: band_text.clone(),
                            icon: rsx! {
                                Lock { class: "size-3" }
                            },
                            tone,
                            size: Size::Sm,
                        }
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

    rsx! {
        div { class: format!("fixed inset-0 z-50 overflow-y-auto {} {}", theme.bg(), theme.text()),
            ScreenHeader {
                title: heading,
                kicker,
                size: Size::Sm,
                sticky: true,
                on_back: move |_| on_close.call(()),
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
                            icon: rsx! {
                                ChevronLeft { class: "size-4" }
                            },
                            variant: ButtonVariant::Outline,
                            onclick: move |_| {
                                let n = number - 1;
                                store::write(|tx| library::set_chapter(tx, &id_prev, n));
                                chapter.set(n);
                            },
                        }
                    }
                    div { class: "flex-1",
                        Button {
                            label: next_label,
                            icon: rsx! {
                                ChevronRight { class: "size-4" }
                            },
                            full_width: true,
                            onclick: move |_| {
                                let done = current_id.clone();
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
                    icon: rsx! {
                        Trash2 { class: "size-4" }
                    },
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
