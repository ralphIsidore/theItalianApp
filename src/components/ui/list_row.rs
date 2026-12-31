use dioxus::prelude::*;

use super::theme::{use_theme, Size, Tone};

/// One horizontal row: a thumbnail, text, and something on the right.
/// Book rows, song rows and example sentences.
///
/// ```ignore
/// ListRow { cover: true, thumb_tone: Tone::Purple, title: "La piccola libreria",
///           meta: "ch. 4 of 12", trailing: rsx! { Pill { label: "96%", tone: Tone::Green } } }
/// ListRow { thumb_icon: rsx! { Music { class: "size-5" } }, title: "Cielo di Napoli",
///           trailing: rsx! { Button { label: "Sing", size: Size::Sm, tone: Tone::Pink } } }
/// ```
#[component]
pub fn ListRow(
    thumb_icon: Option<Element>,
    #[props(into)] thumb_image: Option<String>,
    // draw the thumbnail as a 44x60 book cover
    #[props(default)] cover: bool,
    #[props(default = Tone::Pink)] thumb_tone: Tone,
    #[props(into)] title: String,
    #[props(into)] meta: Option<String>,
    // replaces the title and meta, e.g. a Sentence
    content: Option<Element>,
    trailing: Option<Element>,
    #[props(default)] size: Size,
    #[props(default = true)] boxed: bool,
    // instance state, owned by the parent
    #[props(default)] selected: bool,
    #[props(default)] disabled: bool,
    onclick: Option<EventHandler<MouseEvent>>,
) -> Element {
    let theme = use_theme();
    let c = theme.tone(thumb_tone);

    let (pad, thumb) = match size {
        Size::Sm => ("p-2 gap-2.5", "size-8"),
        Size::Md => ("p-3 gap-3", "size-10"),
        Size::Lg => ("p-4 gap-4", "size-14"),
    };
    let skin = if boxed {
        let edge = if selected { c.border } else { theme.line() };
        format!("rounded-2xl border {} {edge}", theme.surface())
    } else {
        format!("border-b {}", theme.line())
    };
    let dim = if disabled { "opacity-50" } else { "" };
    let press = if onclick.is_some() && !disabled { "cursor-pointer" } else { "" };
    let class = format!("flex w-full items-center {pad} {skin} {dim} {press}");
    let icon_box = format!("flex shrink-0 items-center justify-center rounded-[10px] {thumb} {}", c.soft);
    let cover_box = format!("h-[60px] w-[44px] shrink-0 overflow-hidden rounded-md {}", c.fill);
    let muted = theme.muted();

    let thumbnail: Option<Element> = if cover {
        Some(rsx! {
            div { class: "{cover_box}",
                if let Some(src) = thumb_image {
                    img {
                        class: "size-full object-cover",
                        src: "{src}",
                        alt: "",
                    }
                }
            }
        })
    } else if let Some(src) = thumb_image {
        Some(rsx! {
            img {
                class: "shrink-0 rounded-[10px] object-cover {thumb}",
                src: "{src}",
                alt: "",
            }
        })
    } else {
        thumb_icon.map(|i| rsx! {
            div { class: "{icon_box}", {i} }
        })
    };

    let middle: Element = match content {
        Some(el) => el,
        None => rsx! {
            div { class: "truncate text-sm font-bold", "{title}" }
            if let Some(m) = meta {
                div { class: "truncate text-xs {muted}", "{m}" }
            }
        },
    };

    rsx! {
        div {
            class: "{class}",
            onclick: move |e| {
                if !disabled {
                    if let Some(h) = onclick {
                        h.call(e);
                    }
                }
            },
            if let Some(t) = thumbnail {
                {t}
            }
            div { class: "flex min-w-0 flex-1 flex-col gap-0.5", {middle} }
            if let Some(t) = trailing {
                // a button in here won't also open the row
                div { class: "shrink-0", onclick: move |e| e.stop_propagation(), {t} }
            }
        }
    }
}

