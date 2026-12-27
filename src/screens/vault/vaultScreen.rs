//! The Vault: shelves that fill up like a sticker album and turn gold when the
//! current tier is mastered, one shelf's terms split into mastered / learning /
//! locked, and a search over every word. All text is English here; the Italian
//! comes from data/strings/it.json.

use dioxus::prelude::*;
use icons::{Coins, Library, Lock, Sprout, Star};

use super::data::{self, Shelf};
use crate::app_data::use_app_data;
use crate::components::*;
use crate::shared_data::{Status, TermSummary};
use crate::store;

/// Points a term needs on its tier track to count as mastered.
const TIER_POINTS: f32 = 10.0;

/// Shelf tones, rotated through the grid by shelf index.
const SHELF_TONES: [Tone; 6] = [
    Tone::Blue,
    Tone::Green,
    Tone::Coral,
    Tone::Purple,
    Tone::Pink,
    Tone::Gold,
];

/// The shelf open on the shelf view.
#[derive(Clone)]
struct OpenShelf {
    id: String,
    name: String,
}

/// Put numbers into a translated template like "Tier {n} · {m}/{t}".
fn fill2(template: &str, n: u32, m: u32, t: u32) -> String {
    template
        .replace("{n}", &n.to_string())
        .replace("{m}", &m.to_string())
        .replace("{t}", &t.to_string())
}

/// The English kind of a term; its row's meta line runs it through `theme.t`.
fn kind_label(kind: &str) -> &'static str {
    match kind {
        "phrase" => "Phrase",
        "idiom" => "Idiom",
        _ => "Word",
    }
}

/// Which tab a term belongs on: 0 mastered, 1 learning, 2 locked.
fn group(term: &TermSummary) -> usize {
    match term.status {
        Some(Status::Mastered) => 0,
        Some(Status::Familiar) => 1,
        Some(Status::Locked) if term.points > 0.0 => 1,
        _ => 2,
    }
}

#[component]
pub fn VaultScreen() -> Element {
    let theme = use_theme();
    let app = use_app_data();

    let mut query = use_signal(String::new);
    let mut open = use_signal(|| None::<OpenShelf>);
    let mut tab = use_signal(|| 0usize);

    let coins = app.player.read().coins;
    let shelves = app.shelves.read().clone();
    let helpers = use_hook(|| store::read(data::helpers).unwrap_or_default());

    let open_shelf = open();
    // The open shelf's terms, read for exactly the shelf that is open right now.
    let terms: Vec<TermSummary> = match &open_shelf {
        Some(shelf) => store::read(|c| data::shelf_terms(c, &shelf.id)).unwrap_or_default(),
        None => Vec::new(),
    };
    let query_text = query();
    let found: Vec<TermSummary> = if query_text.is_empty() {
        Vec::new()
    } else {
        store::read(|c| data::search_terms(c, &query_text, 30)).unwrap_or_default()
    };

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            if let Some(shelf) = open_shelf {
                ShelfView {
                    key: "{shelf.id}",
                    name: shelf.name,
                    terms,
                    tab,
                    on_back: move |_| open.set(None),
                }
            } else {
                ScreenHeader {
                    title: theme.t("Vault"),
                    size: Size::Lg,
                    trailing: rsx! {
                        Pill {
                            label: "",
                            value: coins.to_string(),
                            icon: rsx! {
                                Coins { class: "size-3.5" }
                            },
                            tone: Tone::Gold,
                        }
                    },
                }
                div { class: "px-4 pt-4 flex flex-col gap-4",
                    SearchField { value: query(), on_input: move |q| query.set(q) }
                    if query_text.is_empty() {
                        if shelves.is_empty() {
                            Card { title: theme.t("Your vault is empty") }
                        } else {
                            ShelfGrid {
                                shelves,
                                on_open: move |(id, name): (String, String)| {
                                    // start on the first tab that has words in it
                                    let terms = store::read(|c| data::shelf_terms(c, &id)).unwrap_or_default();
                                    let first = (0..3).find(|g| terms.iter().any(|t| group(t) == *g)).unwrap_or(2);
                                    tab.set(first);
                                    open.set(Some(OpenShelf { id, name }));
                                },
                            }
                        }
                    } else if found.is_empty() {
                        p { class: format!("text-sm {}", theme.muted()),
                            {theme.t("No words found")}
                        }
                    } else {
                        div { class: "flex flex-col gap-2",
                            for term in found {
                                TermRow { key: "{term.id}", term }
                            }
                        }
                    }
                    HelperList { helpers }
                }
            }
        }
    }
}

/// The 2-column grid of shelves: one tile each, tones rotated by index.
#[component]
fn ShelfGrid(shelves: Vec<Shelf>, on_open: EventHandler<(String, String)>) -> Element {
    let theme = use_theme();
    let tiles: Vec<Element> = shelves
        .iter()
        .enumerate()
        .map(|(i, shelf)| {
            let tone = SHELF_TONES[i % SHELF_TONES.len()];
            let state = if shelf.complete {
                TileState::Complete
            } else if shelf.locked {
                TileState::Locked
            } else {
                TileState::Normal
            };
            let meta = fill2(
                theme.t("Tier {n} · {m}/{t}"),
                shelf.tier,
                shelf.mastered,
                shelf.total,
            );
            let id = shelf.shelf_id.clone();
            let name = shelf.name.clone();
            rsx! {
                Tile {
                    key: "{i}",
                    title: name.clone(),
                    meta,
                    progress: shelf.progress(),
                    state,
                    tone,
                    icon: rsx! {
                        Library { class: "size-5" }
                    },
                    onclick: move |_| on_open.call((id.clone(), name.clone())),
                }
            }
        })
        .collect();
    rsx! {
        div { class: "grid grid-cols-2 gap-3",
            for tile in tiles {
                {tile}
            }
        }
    }
}

/// One open shelf: its terms split into mastered / learning / locked tabs.
#[component]
fn ShelfView(
    name: String,
    terms: Vec<TermSummary>,
    tab: Signal<usize>,
    on_back: EventHandler<()>,
) -> Element {
    let theme = use_theme();

    let active = tab();
    let visible: Vec<TermSummary> = terms.into_iter().filter(|t| group(t) == active.min(2)).collect();

    rsx! {
        ScreenHeader {
            title: name,
            kicker: theme.t("Vault"),
            size: Size::Sm,
            on_back: move |_| on_back.call(()),
        }
        TopTabs {
            tabs: vec![
                Tab::new(
                    "Mastered",
                    || {
                        rsx! {
                            Star { class : "size-5" }
                        }
                    },
                ),
                Tab::new(
                    "Learning",
                    || {
                        rsx! {
                            Sprout { class : "size-5" }
                        }
                    },
                ),
                Tab::new(
                    "Locked",
                    || {
                        rsx! {
                            Lock { class : "size-5" }
                        }
                    },
                ),
            ],
            active: tab,
        }
        div { class: "px-4 pt-4 flex flex-col gap-2",
            if visible.is_empty() {
                p { class: format!("text-sm {}", theme.muted()), {theme.t("Nothing here yet")} }
            } else {
                for term in visible {
                    TermRow { key: "{term.id}", term }
                }
            }
        }
    }
}

/// One term as a row: kind as meta, a status icon, and its points toward mastery.
#[component]
fn TermRow(term: TermSummary) -> Element {
    let theme = use_theme();
    let kind = theme.t(kind_label(&term.kind));
    let mastered = term.status == Some(Status::Mastered);
    let (icon, tone) = match term.status {
        Some(Status::Mastered) => (rsx! {
            Star { class: "size-5" }
        }, Tone::Gold),
        Some(Status::Familiar) => (rsx! {
            Sprout { class: "size-5" }
        }, Tone::Green),
        _ => (rsx! {
            Lock { class: "size-5" }
        }, Tone::Neutral),
    };
    rsx! {
        ListRow {
            title: term.text,
            meta: kind,
            thumb_icon: icon,
            thumb_tone: tone,
            trailing: rsx! {
                if mastered {
                    Pill { label: theme.t("Mastered"), tone: Tone::Gold, size: Size::Sm }
                } else {
                    div { class: "w-16",
                        Progress {
                            value: term.points.min(TIER_POINTS),
                            max: TIER_POINTS,
                            tone: Tone::Gold,
                        }
                    }
                }
            },
        }
    }
}

/// The helpers: tiny words the learner always knows, never practised.
#[component]
fn HelperList(helpers: Vec<TermSummary>) -> Element {
    let theme = use_theme();
    rsx! {
        div { class: "flex flex-col gap-2",
            h3 { class: "font-bold", {theme.t("Helpers")} }
            p { class: format!("text-sm {}", theme.muted()),
                {theme.t("Tiny words you always know. They are never practised.")}
            }
            div { class: "flex flex-wrap gap-2",
                for helper in helpers {
                    Pill {
                        key: "{helper.id}",
                        label: helper.text,
                        tone: Tone::Neutral,
                        size: Size::Sm,
                    }
                }
            }
        }
    }
}
