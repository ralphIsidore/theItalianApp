//! The Vault: shelves that fill up like a sticker album and turn gold when the
//! current tier is mastered, one shelf's terms split into mastered / learning /
//! locked, and a search over every word. All text is English here; the Italian
//! comes from data/strings/it.json.

use dioxus::prelude::*;
use icons::{Coins, Library, Lock, Sprout, Star};

use super::data::{self, MasteryTarget, Shelf};
use crate::app_data::use_app_data;
use crate::components::*;
use crate::shared_data::{Status, TermSummary};
use crate::store;

/// The first word on a theme's shelves that has a picture (its term id).
/// Looked up here, so this screen works with any version of data.rs.
fn shelf_picture(theme_id: &str) -> Option<String> {
    let ids: Vec<String> = store::read(|conn| {
        conn.prepare(
            "SELECT st.term_id FROM shelf_terms st JOIN shelves s ON s.id = st.shelf_id
             WHERE s.theme_id = ?1 ORDER BY s.tier LIMIT 60",
        )?
        .query_map(rusqlite::params![theme_id], |r| r.get(0))?
        .collect()
    })
    .unwrap_or_default();
    ids.into_iter().find(|id| crate::pictures::has_any(id))
}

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
    // familiar words and what mastering each one pays (read fresh each visit)
    let targets: Vec<MasteryTarget> = store::read(data::mastery_targets).unwrap_or_default();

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
                    // words your stories brought in, to learn next
                    if query_text.is_empty() {
                        crate::vault_news::UpNextCard {}
                    }
                    if query_text.is_empty() && !targets.is_empty() {
                        MasteringList { targets }
                    }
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

/// How many mastering rows show before "Show all".
const MASTERING_ROWS: usize = 5;

/// Words you're familiar with, closest to mastered first, each with the
/// coins mastering it pays: easy words pay less, harder ones more.
#[component]
fn MasteringList(targets: Vec<MasteryTarget>) -> Element {
    let theme = use_theme();
    let mut show_all = use_signal(|| false);
    let total = targets.len();
    let shown: Vec<MasteryTarget> = if show_all() { targets } else { targets.into_iter().take(MASTERING_ROWS).collect() };
    let more = total.saturating_sub(MASTERING_ROWS);
    let toggle_label = if show_all() {
        theme.t("Show fewer").to_string()
    } else {
        theme.t("Show all {n}").replace("{n}", &total.to_string())
    };
    rsx! {
        section { class: "flex flex-col gap-2",
            div { class: "flex items-baseline justify-between",
                h2 { class: "text-base font-bold", {theme.t("Mastering")} }
                span { class: format!("text-xs {}", theme.muted()),
                    {theme.t("Master a word to earn its coins")}
                }
            }
            for target in shown {
                MasteringRow { key: "{target.term.id}", target }
            }
            if more > 0 {
                button {
                    class: format!("text-sm font-semibold self-start {}", theme.tone(Tone::Gold).fg),
                    onclick: move |_| show_all.set(!show_all()),
                    "{toggle_label}"
                }
            }
        }
    }
}

/// One familiar word: its level, its points toward mastery, and its reward.
#[component]
fn MasteringRow(target: MasteryTarget) -> Element {
    let theme = use_theme();
    let term = target.term;
    let level = term.level.clone().unwrap_or_default();
    let points = format!("{} · {}/{}", level, term.points.min(TIER_POINTS).floor(), TIER_POINTS);
    let reward = format!("+{}", target.coins);
    let thumb = if crate::pictures::has_any(&term.id) {
        crate::pictures::view(&term.id, "text-xl", "size-10")
    } else {
        rsx! {
            Sprout { class: "size-5" }
        }
    };
    rsx! {
        ListRow {
            title: term.text,
            meta: points.trim_start_matches(" · ").to_string(),
            thumb_icon: thumb,
            thumb_tone: Tone::Green,
            trailing: rsx! {
                Pill {
                    label: "",
                    value: reward,
                    icon: rsx! {
                        Coins { class: "size-3.5" }
                    },
                    tone: Tone::Gold,
                    size: Size::Sm,
                }
            },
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
                (shelf.familiar + shelf.mastered),
                shelf.total,
            );
            let id = shelf.shelf_id.clone();
            let name = shelf.name.clone();
            // the shelf's own picture, or the shelf icon if none of its words has one
            let icon = match shelf_picture(&shelf.theme_id) {
                Some(term) => crate::pictures::view(&term, "text-xl", "size-8"),
                None => rsx! {
                    Library { class: "size-5" }
                },
            };
            // the shelf style bought in the Market frames each tile
            let frame = theme.shelf_frame();
            rsx! {
                div { key: "{i}", class: frame,
                    Tile {
                        title: name.clone(),
                        meta,
                        progress: shelf.progress(),
                        state,
                        tone,
                        icon,
                        onclick: move |_| on_open.call((id.clone(), name.clone())),
                    }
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
    let tone = match term.status {
        Some(Status::Mastered) => Tone::Gold,
        Some(Status::Familiar) => Tone::Green,
        _ => Tone::Neutral,
    };
    // the word's picture is the hint to what it means; the status shows in the colour
    let icon = match (crate::pictures::has_any(&term.id), term.status) {
        (true, _) => crate::pictures::view(&term.id, "text-xl", "size-10"),
        (false, Some(Status::Mastered)) => rsx! {
            Star { class: "size-5" }
        },
        (false, Some(Status::Familiar)) => rsx! {
            Sprout { class: "size-5" }
        },
        (false, _) => rsx! {
            Lock { class: "size-5" }
        },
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
