use dioxus::prelude::*;

use super::theme::{use_theme, Size, Tone};

/// Bars showing the shape of a voice clip. One row for playback; add
/// `compare` for the native-vs-you view on Pronounce.
///
/// ```ignore
/// Wave { bars: native.clone(), label: "Native", compare: mine.clone(), compare_label: theme.t("You", "Tu"),
///        match_pct: 84, progress: position(), on_seek: move |p| seek(p) }
/// ```
#[component]
pub fn Wave(
    // loudness 0.0 to 1.0 per bar, computed by the parent from the audio
    bars: Vec<f32>,
    #[props(default = Tone::Blue)] tone: Tone,
    #[props(into)] label: Option<String>,
    compare: Option<Vec<f32>>,
    #[props(default = Tone::Green)] compare_tone: Tone,
    #[props(into)] compare_label: Option<String>,
    match_pct: Option<u8>,
    #[props(default)] size: Size,
    #[props(default = true)] boxed: bool,
    // instance state, owned by the parent
    progress: Option<f32>,
    #[props(default)] recording: bool,
    on_seek: Option<EventHandler<f32>>,
) -> Element {
    let theme = use_theme();

    let row_h = match size {
        Size::Sm => "h-6",
        Size::Md => "h-9",
        Size::Lg => "h-14",
    };
    let skin = if boxed {
        format!("rounded-[22px] border p-4 {} {}", theme.surface(), theme.line())
    } else {
        String::new()
    };
    let has_labels = label.is_some() || compare_label.is_some();
    let score = match_pct.map(|m| {
        let colour = if m >= 80 {
            theme.tone(Tone::Green).fg
        } else if m >= 50 {
            theme.tone(Tone::Gold).fg
        } else {
            theme.tone(Tone::Coral).fg
        };
        (format!("text-[13px] font-bold {colour}"), format!("{m}% {}", theme.t("match", "di somiglianza")))
    });
    let aria = match match_pct {
        Some(m) => format!("{} {m}%", theme.t("Native and your recording, match", "Nativo e la tua registrazione, somiglianza")),
        None => theme.t("Voice recording", "Registrazione vocale").to_string(),
    };

    let main_fill = theme.tone(tone).fill;
    let compare_fill = theme.tone(compare_tone).fill;
    let label_class = theme.muted();

    rsx! {
        div { class: "flex flex-col gap-2.5 {skin}", role: "img", "aria-label": "{aria}",
            WaveRow {
                bars: bars.clone(),
                fill: main_fill,
                label: label.clone().unwrap_or_default(),
                show_label: has_labels,
                label_class: label_class,
                height: row_h,
                progress: progress,
                pulse: false,
                on_seek: on_seek,
            }
            if let Some(other) = compare {
                WaveRow {
                    bars: other,
                    fill: compare_fill,
                    label: compare_label.clone().unwrap_or_default(),
                    show_label: has_labels,
                    label_class: label_class,
                    height: row_h,
                    progress: progress,
                    pulse: recording,
                    on_seek: on_seek,
                }
            }
            if let Some((class, text)) = score {
                div { class: "flex justify-end {class}", "{text}" }
            }
        }
    }
}

/// One row of bars. Private to Wave.
#[component]
fn WaveRow(
    bars: Vec<f32>,
    fill: &'static str,
    label: String,
    show_label: bool,
    label_class: &'static str,
    height: &'static str,
    // these two are passed straight through from Wave, so they take an Option as-is
    #[props(!optional)] progress: Option<f32>,
    pulse: bool,
    #[props(!optional)] on_seek: Option<EventHandler<f32>>,
) -> Element {
    let count = bars.len().max(1) as f32;
    let pulse_class = if pulse { "animate-pulse" } else { "" };
    let cells: Vec<(usize, String, f32)> = bars
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let pos = i as f32 / count;
            let dim = match progress {
                Some(p) if pos > p => "opacity-30",
                _ => "",
            };
            let pct = (b.clamp(0.0, 1.0) * 100.0).max(8.0);
            (i, format!("min-h-[3px] flex-1 rounded-sm {fill} {dim} {pulse_class}"), pct)
        })
        .collect();

    rsx! {
        div { class: "flex items-center gap-2.5",
            if show_label {
                span { class: "w-12 shrink-0 text-[11px] {label_class}", "{label}" }
            }
            div { class: "flex flex-1 items-center gap-0.5 {height}",
                for (i , class , pct) in cells {
                    span {
                        key: "{i}",
                        class: "{class}",
                        style: "height: {pct}%",
                        onclick: move |_| {
                            if let Some(h) = on_seek {
                                h.call(i as f32 / count);
                            }
                        },
                    }
                }
            }
        }
    }
}
