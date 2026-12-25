//! calender.rs — when you practise: days down the side, hours across.
//!
//! Drop this file in src/components/ and add to src/components/mod.rs:
//!     mod calender; pub use calender::*;
//!
//! Use:
//!     Calender {}                        // reads your practice hours from app data
//!     Calender { counts: my_counts }     // or pass your own 168 numbers
//!
//! Needs: crate::components::{use_theme, Tone, Size} (the ui folder) and, for
//! `Calender {}` with no counts, `hours` in app_data.rs (screens/key/data.rs::practice_hours).

use dioxus::prelude::*;

use crate::app_data::AppData;
use crate::components::{use_theme, Size, Tone};

/// Days down the side (Monday on top), hours across (midnight on the left).
/// Each square is shaded by how much you practised in that hour over the last
/// few weeks. Empty hours are faint, never a warning.
#[component]
pub fn Calender(
    // 168 numbers: Monday 00:00-00:59 first, then Monday 01:00 ... Sunday 23:00.
    // Any non-negative amount (practice answers, minutes): only the relative size matters.
    // Leave out to use your practice history from app data.
    counts: Option<Vec<u32>>,
    #[props(default = Tone::Green)] tone: Tone,
    // 1 = a column per hour (24 columns); 2 or 3 = a column per 2 or 3 hours (12 or 8 columns)
    #[props(default = 1)] hours_per_column: u8,
    // Sm / Md / Lg = gap between squares and corner roundness (squares fill the width)
    #[props(default)] size: Size,
    // "Less □□□■ More" under the grid
    #[props(default = true)] show_legend: bool,
    // "You practise most on Tue around 19:00"
    #[props(default = true)] show_peak: bool,
) -> Element {
    let theme = use_theme();
    // always asked for (hooks must run in the same order every time); used only without `counts`
    let app_data = try_use_context::<AppData>();
    let counts: Vec<u32> = match counts {
        Some(given) => given,
        None => app_data.map(|d| d.hours.read().counts.clone()).unwrap_or_else(|| vec![0; 168]),
    };
    let fill = theme.tone(tone).fill;
    let muted = theme.muted();
    // empty hours: just enough to see the grid
    let faint = if theme.dark { "bg-white/[0.06]" } else { "bg-gray-900/[0.06]" };
    let (gap, radius) = match size {
        Size::Sm => ("gap-px", "rounded-[2px]"),
        Size::Md => ("gap-[2px]", "rounded-[2px]"),
        Size::Lg => ("gap-[3px]", "rounded-[3px]"),
    };

    // group the 24 hours into columns
    let per = hours_per_column.clamp(1, 6) as usize;
    let columns = (24 + per - 1) / per;
    let mut grid = vec![0u32; 7 * columns];
    for day in 0..7 {
        for hour in 0..24 {
            let n = counts.get(day * 24 + hour).copied().unwrap_or(0);
            grid[day * columns + hour / per] += n;
        }
    }
    let max = grid.iter().copied().max().unwrap_or(0);

    // four shades of the tone, by share of the busiest square
    let shade = |n: u32| -> Option<&'static str> {
        if n == 0 || max == 0 {
            return None;
        }
        let share = n as f32 / max as f32;
        Some(if share > 0.75 { "1" } else if share > 0.5 { "0.75" } else if share > 0.25 { "0.5" } else { "0.3" })
    };

    let day_names = [
        theme.t("Mon"),
        theme.t("Tue"),
        theme.t("Wed"),
        theme.t("Thu"),
        theme.t("Fri"),
        theme.t("Sat"),
        theme.t("Sun"),
    ];

    // rows: (day label, cells as (class, style))
    let rows: Vec<(&str, Vec<(String, String)>)> = (0..7)
        .map(|day| {
            let cells = (0..columns)
                .map(|col| match shade(grid[day * columns + col]) {
                    Some(opacity) => (format!("{radius} {fill}"), format!("opacity: {opacity}")),
                    None => (format!("{radius} {faint}"), String::new()),
                })
                .collect();
            (day_names[day], cells)
        })
        .collect();

    // hour labels under the grid: 0, 6, 12, 18
    let hour_labels: Vec<String> = (0..columns)
        .map(|col| {
            let hour = col * per;
            if hour % 6 == 0 { format!("{hour:02}") } else { String::new() }
        })
        .collect();

    // the busiest single hour, for the line under the grid
    let peak = counts
        .iter()
        .take(168)
        .enumerate()
        .max_by_key(|(_, n)| **n)
        .filter(|(_, n)| **n > 0)
        .map(|(i, _)| format!("{} {} {:02}:00", day_names[i / 24], theme.t("around"), i % 24));
    let peak_text = peak.map(|when| format!("{} {when}", theme.t("You practise most on")));
    let empty_text = theme.t("Your practice times will show here.");
    let less = theme.t("Less");
    let more = theme.t("More");
    let legend = ["0.3", "0.5", "0.75", "1"];

    let template = format!("grid-template-columns: auto repeat({columns}, minmax(0, 1fr))");
    let aria = theme.t("When you practise, by day and hour");

    rsx! {
        div { class: "flex w-full flex-col gap-3",
            div {
                class: "grid w-full items-center {gap}",
                style: "{template}",
                role: "img",
                "aria-label": "{aria}",
                for (day , (name , cells)) in rows.into_iter().enumerate() {
                    div {
                        key: "d{day}",
                        class: "pr-1.5 text-[10px] leading-none {muted}",
                        "{name}"
                    }
                    for (col , (class , style)) in cells.into_iter().enumerate() {
                        span {
                            key: "c{day}-{col}",
                            class: "block aspect-square w-full {class}",
                            style: "{style}",
                        }
                    }
                }
                // hour labels
                span { key: "corner" }
                for (col , label) in hour_labels.into_iter().enumerate() {
                    span {
                        key: "h{col}",
                        class: "overflow-visible whitespace-nowrap pt-1 text-[9px] leading-none {muted}",
                        "{label}"
                    }
                }
            }
            div { class: "flex items-center justify-between gap-3 text-xs {muted}",
                if show_peak {
                    span {
                        match peak_text {
                            Some(t) => rsx! { "{t}" },
                            None => rsx! { "{empty_text}" },
                        }
                    }
                }
                if show_legend {
                    span { class: "ml-auto flex shrink-0 items-center gap-1 text-[10px]",
                        "{less}"
                        span { class: "size-2.5 {radius} {faint}" }
                        for (i , opacity) in legend.iter().enumerate() {
                            span {
                                key: "l{i}",
                                class: "size-2.5 {radius} {fill}",
                                style: "opacity: {opacity}",
                            }
                        }
                        "{more}"
                    }
                }
            }
        }
    }
}
