use dioxus::prelude::*;

use super::glyphs::{Lock, Star};
use super::theme::{use_theme, Size, Tone};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum TileState {
    #[default]
    Normal,
    /// Border in the tone (a chosen character, a chosen game).
    Selected,
    /// Gold everywhere with a star (a finished shelf).
    Complete,
    /// Dimmed with a lock; presses are ignored.
    Locked,
}

/// A square-ish card for grids: Vault shelves, practice games, bag items,
/// loot rewards, chat characters.
///
/// ```ignore
/// Tile { tone: Tone::Blue, icon: rsx! { Coffee { class: "size-5" } }, title: "Al bar",
///        meta: "Tier 3 · 7 of 11", progress: 0.64, onclick: move |_| open_shelf("bar") }
/// Tile { size: Size::Sm, tone: Tone::Gold, icon: rsx! { Zap { class: "size-5" } }, title: "Energy", count: 3 }
/// ```
#[component]
pub fn Tile(
    #[props(default)] tone: Tone,
    #[props(default)] size: Size,
    icon: Option<Element>,
    #[props(into)] initial: Option<String>,
    #[props(into)] title: String,
    #[props(into)] meta: Option<String>,
    progress: Option<f32>,
    count: Option<u32>,
    footer: Option<Element>,
    // instance state, owned by the parent
    #[props(default)] state: TileState,
    onclick: Option<EventHandler<MouseEvent>>,
) -> Element {
    let theme = use_theme();
    let tone = if state == TileState::Complete { Tone::Gold } else { tone };
    let c = theme.tone(tone);
    let mut pressed = use_signal(|| false);
    let locked = state == TileState::Locked;

    let skin = match state {
        TileState::Complete => format!("border {} {}", c.wash, c.border),
        TileState::Selected => format!("border {} {}", theme.surface(), c.border),
        _ => format!("border {} {}", theme.surface(), theme.line()),
    };
    let (sizing, align, icon_box) = match size {
        Size::Sm => ("min-h-[80px] p-2.5 gap-1.5", "items-center text-center", "size-10"),
        Size::Md => ("h-[150px] p-3.5 gap-2", "items-start", "size-10"),
        Size::Lg => ("h-[190px] p-4 gap-2.5", "items-start", "size-12"),
    };
    let title_size = if size == Size::Sm { "text-xs" } else { "text-[15px]" };
    let dim = if locked { "opacity-40" } else { "" };
    let press = if pressed() && !locked && onclick.is_some() { "scale-[0.97]" } else { "" };
    let class = format!("relative flex flex-col rounded-[18px] transition {sizing} {align} {skin} {dim} {press}");
    let icon_class = format!("flex shrink-0 items-center justify-center rounded-xl {icon_box} {}", c.soft);
    let initial_class = format!("flex size-12 shrink-0 items-center justify-center rounded-full text-xl font-extrabold {}", c.soft);
    let meta_class = format!("text-[11px] {}", if state == TileState::Complete { c.fg } else { theme.muted() });
    let counter = format!(
        "absolute top-1.5 right-1.5 flex h-[18px] min-w-[18px] items-center justify-center rounded-full px-1 text-[10px] font-extrabold {}",
        theme.counter()
    );
    let corner_icon = format!("absolute top-3 right-3 {}", c.fg);
    let track = theme.track();
    let fill = c.fill;
    let bar_pct = match state {
        TileState::Complete => Some(100.0),
        _ => progress.map(|p| p.clamp(0.0, 1.0) * 100.0),
    };
    let count = count.filter(|n| *n > 0);
    let muted = theme.muted();

    // corner: lock, star or counter
    let corner: Option<Element> = if locked {
        Some(rsx! {
            span { class: "absolute top-3 right-3 {muted}", Lock { class: "size-4" } }
        })
    } else if state == TileState::Complete {
        Some(rsx! {
            span { class: "{corner_icon}", Star { class: "size-5 fill-current" } }
        })
    } else {
        count.map(|n| rsx! {
            span { class: "{counter}", "{n}" }
        })
    };

    // a letter (chat characters) wins over an icon
    let avatar: Option<Element> = match (initial, icon) {
        (Some(letter), _) => Some(rsx! {
            div { class: "{initial_class}", "{letter}" }
        }),
        (None, Some(i)) => Some(rsx! {
            div { class: "{icon_class}", {i} }
        }),
        (None, None) => None,
    };

    rsx! {
        div {
            class: "{class}",
            role: if onclick.is_some() { "button" } else { "group" },
            "aria-disabled": "{locked}",
            onmousedown: move |_| pressed.set(true),
            onmouseup: move |_| pressed.set(false),
            onmouseleave: move |_| pressed.set(false),
            ontouchstart: move |_| pressed.set(true),
            ontouchend: move |_| pressed.set(false),
            onclick: move |e| {
                if !locked {
                    if let Some(h) = onclick {
                        h.call(e);
                    }
                }
            },

            if let Some(mark) = corner {
                {mark}
            }
            if let Some(a) = avatar {
                {a}
            }

            div { class: "font-bold leading-tight {title_size}", "{title}" }
            if let Some(m) = meta {
                div { class: "{meta_class}", "{m}" }
            }

            if let Some(f) = footer {
                div { class: "mt-auto", {f} }
            }
            if let Some(p) = bar_pct {
                div { class: "mt-auto h-1.5 w-full overflow-hidden rounded-full {track}",
                    div { class: "h-full rounded-full transition-all duration-300 {fill}", style: "width: {p}%" }
                }
            }
        }
    }
}
