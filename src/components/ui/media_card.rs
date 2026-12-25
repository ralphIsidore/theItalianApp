use dioxus::prelude::*;

use super::glyphs::{Lock, Pause, Play};
use super::theme::{use_theme, Size, Tone};

/// A card with a picture on top, for series and episodes.
///
/// ```ignore
/// MediaCard { title: "Il faro di Positano", meta: "Next: ep. 3", meta_right: "2 of 8",
///             progress: 0.25, playing: playing(), on_play: move |_| toggle(),
///             overlay: rsx! { Pill { label: "72%", tone: Tone::Green, size: Size::Sm } } }
/// ```
#[component]
pub fn MediaCard(
    #[props(into)] image: Option<String>,
    #[props(default = Tone::Blue)] tone: Tone,
    #[props(into)] title: String,
    #[props(into)] meta: Option<String>,
    #[props(into)] meta_right: Option<String>,
    overlay: Option<Element>,
    progress: Option<f32>,
    #[props(default)] size: Size,
    // instance state, owned by the parent
    #[props(default)] playing: bool,
    #[props(default)] locked: bool,
    on_play: Option<EventHandler<()>>,
    onclick: Option<EventHandler<MouseEvent>>,
) -> Element {
    let theme = use_theme();
    let c = theme.tone(tone);

    let image_h = match size {
        Size::Sm => "h-[72px]",
        Size::Md => "h-24",
        Size::Lg => "h-40",
    };
    let card = format!("overflow-hidden rounded-[22px] border {} {}", theme.surface(), theme.line());
    let dim = if locked { "opacity-50" } else { "" };
    let art_style = theme.gradient_style(tone);
    let play_btn = if theme.dark {
        "relative flex size-12 items-center justify-center rounded-full bg-black/60 text-white"
    } else {
        "relative flex size-12 items-center justify-center rounded-full bg-white/80 text-gray-900"
    };
    let play_label = if playing { theme.t("Pause", "Pausa") } else { theme.t("Play", "Riproduci") };
    let muted = theme.muted();
    let track = theme.track();
    let fill = c.fill;
    let pct = progress.map(|p| p.clamp(0.0, 1.0) * 100.0);
    let show_meta = meta.is_some() || meta_right.is_some();
    let left = meta.unwrap_or_default();
    let right = meta_right.unwrap_or_default();

    rsx! {
        div {
            class: "{card} {dim}",
            onclick: move |e| {
                if !locked {
                    if let Some(h) = onclick {
                        h.call(e);
                    }
                }
            },
            div { class: "relative flex items-center justify-center {image_h}", style: "{art_style}",
                if let Some(src) = image {
                    img { class: "absolute inset-0 size-full object-cover", src: "{src}", alt: "" }
                }
                if let Some(o) = overlay {
                    div { class: "absolute top-2.5 right-2.5", {o} }
                }
                if locked {
                    span { class: "{play_btn}", Lock { class: "size-5" } }
                } else {
                    button {
                        class: "{play_btn}",
                        "aria-label": "{play_label}",
                        onclick: move |e| {
                            e.stop_propagation();
                            if let Some(h) = on_play {
                                h.call(());
                            }
                        },
                        if playing {
                            Pause { class: "size-5" }
                        } else {
                            Play { class: "size-5" }
                        }
                    }
                }
            }
            div { class: "flex flex-col gap-1.5 p-3.5",
                div { class: "font-bold", "{title}" }
                if show_meta {
                    div { class: "flex justify-between text-xs {muted}",
                        span { "{left}" }
                        span { "{right}" }
                    }
                }
                if let Some(p) = pct {
                    div { class: "h-1 w-full overflow-hidden rounded-full {track}",
                        div { class: "h-full rounded-full {fill}", style: "width: {p}%" }
                    }
                }
            }
        }
    }
}
