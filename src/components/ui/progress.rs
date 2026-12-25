use dioxus::prelude::*;

use super::theme::{use_theme, Size, Tone};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum ProgressShape {
    /// A rounded track with a filled part.
    #[default]
    Bar,
    /// A circle that fills clockwise from the top.
    Ring,
    /// `max` separate small bars, the first `value` filled ("6 / 10 points").
    Segments,
    /// One bar in two tones: `value` in `tone`, the rest in `second_tone` (80/20 mix).
    Split,
}

/// One way to show how far along something is.
///
/// ```ignore
/// Progress { value: 0.64, tone: Tone::Blue }
/// Progress { shape: ProgressShape::Segments, value: 6.0, max: 10.0, tone: Tone::Gold, show_value: true }
/// Progress { shape: ProgressShape::Split, value: 0.8, tone: Tone::Green, second_tone: Tone::Coral }
/// ```
#[component]
pub fn Progress(
    #[props(default)] shape: ProgressShape,
    value: f32,
    #[props(default = 1.0)] max: f32,
    #[props(default = Tone::Blue)] tone: Tone,
    #[props(default = Tone::Coral)] second_tone: Tone,
    #[props(default)] size: Size,
    #[props(into)] label: Option<String>,
    #[props(default)] show_value: bool,
) -> Element {
    let theme = use_theme();
    let fill = theme.tone(tone).fill;
    let track = theme.track();
    let muted = theme.muted();

    let ratio = if max > 0.0 { (value / max).clamp(0.0, 1.0) } else { 0.0 };
    let pct = ratio * 100.0;
    let value_text = match shape {
        ProgressShape::Segments => format!("{} / {}", value.round() as i32, max.round() as i32),
        _ => format!("{:.0}%", pct),
    };
    let max_attr = max.to_string();
    let now_attr = value.to_string();

    let bar_h = match size {
        Size::Sm => "h-1",
        Size::Md => "h-2",
        Size::Lg => "h-3.5",
    };

    let header = if label.is_some() || show_value {
        let l = label.clone().unwrap_or_default();
        let v = if show_value { value_text.clone() } else { String::new() };
        Some(rsx! {
            div { class: "flex items-baseline justify-between text-xs",
                span { class: "{muted}", "{l}" }
                span { class: "font-bold", "{v}" }
            }
        })
    } else {
        None
    };

    match shape {
        ProgressShape::Bar => rsx! {
            div { class: "flex w-full flex-col gap-1.5",
                if let Some(h) = header {
                    {h}
                }
                div {
                    class: "w-full overflow-hidden rounded-full {track} {bar_h}",
                    role: "progressbar",
                    "aria-valuenow": "{now_attr}",
                    "aria-valuemax": "{max_attr}",
                    div {
                        class: "h-full rounded-full transition-all duration-300 {fill}",
                        style: "width: {pct}%",
                    }
                }
            }
        },

        ProgressShape::Split => {
            let second = theme.tone(second_tone).fill;
            let rest = 100.0 - pct;
            rsx! {
                div { class: "flex w-full flex-col gap-1.5",
                    if let Some(h) = header {
                        {h}
                    }
                    div {
                        class: "flex w-full overflow-hidden rounded-full {bar_h}",
                        role: "progressbar",
                        "aria-valuenow": "{now_attr}",
                        "aria-valuemax": "{max_attr}",
                        div { class: "h-full transition-all duration-300 {fill}", style: "width: {pct}%" }
                        div { class: "h-full transition-all duration-300 {second}", style: "width: {rest}%" }
                    }
                }
            }
        }

        ProgressShape::Segments => {
            let count = (max.round() as usize).clamp(1, 30);
            let filled = value.round().max(0.0) as usize;
            let seg_h = match size {
                Size::Sm => "h-1.5",
                Size::Md => "h-2",
                Size::Lg => "h-2.5",
            };
            let cells: Vec<String> = (0..count)
                .map(|i| {
                    let colour = if i < filled { fill } else { track };
                    format!("flex-1 rounded-full transition-colors duration-300 {seg_h} {colour}")
                })
                .collect();
            rsx! {
                div { class: "flex w-full flex-col gap-1.5",
                    if let Some(h) = header {
                        {h}
                    }
                    div {
                        class: "flex w-full gap-1",
                        role: "progressbar",
                        "aria-valuenow": "{now_attr}",
                        "aria-valuemax": "{max_attr}",
                        for (i , cell) in cells.into_iter().enumerate() {
                            span { key: "{i}", class: "{cell}" }
                        }
                    }
                }
            }
        }

        ProgressShape::Ring => {
            let (d, stroke, text) = match size {
                Size::Sm => (40.0_f32, 4.0_f32, "text-[10px]"),
                Size::Md => (64.0, 6.0, "text-sm"),
                Size::Lg => (96.0, 8.0, "text-xl"),
            };
            let r = (d - stroke) / 2.0;
            let centre = d / 2.0;
            let circ = 2.0 * std::f32::consts::PI * r;
            let offset = circ * (1.0 - ratio);
            let fg = theme.tone(tone).fg;
            let track_text = theme.track_text();
            let middle = if show_value { value_text.clone() } else { label.clone().unwrap_or_default() };
            let below = if show_value { label.clone() } else { None };
            rsx! {
                div {
                    class: "relative inline-flex shrink-0 items-center justify-center",
                    style: "width: {d}px; height: {d}px",
                    role: "progressbar",
                    "aria-valuenow": "{now_attr}",
                    "aria-valuemax": "{max_attr}",
                    svg {
                        width: "{d}",
                        height: "{d}",
                        view_box: "0 0 {d} {d}",
                        class: "-rotate-90",
                        circle {
                            class: "{track_text}",
                            cx: "{centre}",
                            cy: "{centre}",
                            r: "{r}",
                            fill: "none",
                            stroke: "currentColor",
                            stroke_width: "{stroke}",
                        }
                        circle {
                            class: "{fg} transition-all duration-300",
                            cx: "{centre}",
                            cy: "{centre}",
                            r: "{r}",
                            fill: "none",
                            stroke: "currentColor",
                            stroke_width: "{stroke}",
                            stroke_linecap: "round",
                            stroke_dasharray: "{circ}",
                            stroke_dashoffset: "{offset}",
                        }
                    }
                    div { class: "absolute inset-0 flex flex-col items-center justify-center leading-tight",
                        span { class: "font-bold {text}", "{middle}" }
                        if let Some(b) = below {
                            span { class: "text-[10px] {muted}", "{b}" }
                        }
                    }
                }
            }
        }
    }
}
