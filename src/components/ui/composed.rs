//! Pieces built from the other components. Nothing new here, just parts
//! snapped together, so they follow the theme and language for free.

use dioxus::prelude::*;

use super::button::{Button, ButtonVariant};
use super::card::Card;
use super::glyphs::{Mic, Music, Pause, Play, Volume2};
use super::list_row::ListRow;
use super::pill::{Pill, PillVariant};
use super::progress::{Progress, ProgressShape};
use super::theme::{use_theme, Size, Tone};

// ---------- TermHero ----------

/// The top of a term's page: kind and status, picture, the word, its sound,
/// and mastery out of 10.
#[component]
pub fn TermHero(
    #[props(into)] term: String,
    #[props(into)] ipa: Option<String>,
    #[props(into)] kind_label: String,
    #[props(into)] status_label: String,
    #[props(default = Tone::Gold)] status_tone: Tone,
    picture: Option<Element>,
    points: u8,
    #[props(default)] playing: bool,
    on_hear: EventHandler<()>,
) -> Element {
    let theme = use_theme();
    let muted = theme.muted();
    let picture_box = format!(
        "flex size-[88px] shrink-0 items-center justify-center overflow-hidden rounded-[20px] border {} {}",
        theme.deep(),
        theme.line()
    );

    rsx! {
        Card { size: Size::Lg,
            div { class: "flex gap-2",
                Pill { label: kind_label, tone: Tone::Purple, size: Size::Sm }
                Pill { label: status_label, tone: status_tone, size: Size::Sm }
            }
            div { class: "flex items-center gap-3.5",
                if let Some(p) = picture {
                    div { class: "{picture_box}", {p} }
                }
                div { class: "flex min-w-0 flex-1 flex-col gap-1",
                    div { class: "text-[34px] font-extrabold leading-none", "{term}" }
                    if let Some(i) = ipa {
                        div { class: "text-sm {muted}", "{i}" }
                    }
                }
                Button {
                    icon: rsx! { Volume2 { class: "size-5" } },
                    round: true,
                    tone: Tone::Gold,
                    active: playing,
                    aria_label: theme.t("Hear it", "Ascolta"),
                    onclick: move |_| on_hear.call(()),
                }
            }
            Progress {
                shape: ProgressShape::Segments,
                value: points as f32,
                max: 10.0,
                tone: Tone::Gold,
                label: theme.t("Mastery", "Padronanza"),
                show_value: true,
            }
        }
    }
}

// ---------- YourTurnBar ----------

/// The bottom of Chat practice: words to try, the lifeline, and the mic.
#[component]
pub fn YourTurnBar(
    hints: Vec<String>,
    lifelines_left: u32,
    // instance state, owned by the chat screen
    #[props(default)] recording: bool,
    on_mic: EventHandler<()>,
    on_lifeline: EventHandler<()>,
) -> Element {
    let theme = use_theme();
    let gold = theme.tone(Tone::Gold).fg;
    let muted = theme.muted();
    let panel = format!("flex flex-col gap-3 rounded-[22px] border p-3.5 {} {}", theme.deep(), theme.line());
    let lifeline_text = format!("{} · {lifelines_left}", theme.t("Lifeline", "Aiuto"));
    let your_turn = theme.t("Your turn", "Tocca a te");
    let try_using = theme.t("Try using:", "Prova a usare:");
    let mic_label = if recording { theme.t("Stop", "Ferma") } else { theme.t("Hold to speak", "Tieni premuto per parlare") };

    rsx! {
        div { class: "{panel}",
            div { class: "flex items-center justify-between",
                span { class: "text-xs font-bold {gold}", "{your_turn}" }
                span { class: "text-[11px] {muted}", "{try_using}" }
            }
            div { class: "flex flex-wrap gap-2",
                for (i , hint) in hints.into_iter().enumerate() {
                    Pill { key: "{i}", label: hint, variant: PillVariant::Outline }
                }
            }
            div { class: "flex items-center gap-3",
                Button {
                    label: lifeline_text,
                    variant: ButtonVariant::Outline,
                    tone: Tone::Neutral,
                    size: Size::Sm,
                    disabled: lifelines_left == 0,
                    onclick: move |_| on_lifeline.call(()),
                }
                div { class: "flex-1" }
                Button {
                    icon: rsx! { Mic { class: "size-7" } },
                    round: true,
                    size: Size::Lg,
                    tone: Tone::Coral,
                    active: recording,
                    aria_label: mic_label,
                    onclick: move |_| on_mic.call(()),
                }
            }
        }
    }
}

// ---------- SongHeader ----------

/// The song at the top of Sing: title, artist, position, play / pause.
#[component]
pub fn SongHeader(
    #[props(into)] title: String,
    #[props(into)] artist: String,
    #[props(into)] position: String,
    #[props(into)] length: String,
    progress: f32,
    // instance state, owned by the player
    #[props(default)] playing: bool,
    on_toggle: EventHandler<()>,
) -> Element {
    let theme = use_theme();
    let muted = theme.muted();
    let toggle_label = if playing { theme.t("Pause", "Pausa") } else { theme.t("Play", "Riproduci") };
    let toggle_icon = if playing {
        rsx! { Pause { class: "size-5" } }
    } else {
        rsx! { Play { class: "size-5" } }
    };

    rsx! {
        ListRow {
            title: title.clone(),
            thumb_icon: rsx! { Music { class: "size-6" } },
            thumb_tone: Tone::Pink,
            size: Size::Lg,
            boxed: false,
            content: rsx! {
                div { class: "truncate font-bold", "{title}" }
                div { class: "text-xs {muted}", "{artist} · {position} / {length}" }
                Progress { value: progress, tone: Tone::Pink, size: Size::Sm }
            },
            trailing: rsx! {
                Button {
                    icon: toggle_icon,
                    round: true,
                    tone: Tone::Pink,
                    aria_label: toggle_label,
                    onclick: move |_| on_toggle.call(()),
                }
            },
        }
    }
}

// ---------- MediaActions ----------

/// One action button: an id you get back, its label in each language, and its icon.
/// Same idea as your `Tab`.
#[derive(Clone)]
pub struct MediaAction {
    pub id: &'static str,
    pub en: &'static str,
    pub it: &'static str,
    pub icon: fn() -> Element,
}

impl PartialEq for MediaAction {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.en == other.en && self.it == other.it
    }
}

impl MediaAction {
    pub const fn new(id: &'static str, en: &'static str, it: &'static str, icon: fn() -> Element) -> Self {
        Self { id, en, it, icon }
    }
}

/// A row of buttons at the top of a media list: Add, Import file, Wishlist.
#[component]
pub fn MediaActions(actions: Vec<MediaAction>, on_action: EventHandler<&'static str>) -> Element {
    let theme = use_theme();
    let class = format!(
        "flex h-[72px] flex-1 flex-col items-center justify-center gap-1.5 rounded-2xl border text-xs font-semibold {} {}",
        theme.surface(),
        theme.line()
    );

    let items: Vec<(&'static str, &'static str, Element)> = actions
        .iter()
        .map(|a| (a.id, theme.t(a.en, a.it), (a.icon)()))
        .collect();

    rsx! {
        div { class: "flex gap-2.5",
            for (id , label , icon) in items {
                button {
                    key: "{id}",
                    class: "{class}",
                    onclick: move |_| on_action.call(id),
                    {icon}
                    span { "{label}" }
                }
            }
        }
    }
}
