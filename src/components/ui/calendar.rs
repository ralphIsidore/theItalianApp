use dioxus::prelude::*;

use super::theme::{use_theme, Size, Tone};

/// One day on the calendar.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum DayMark {
    /// Didn't practise (or before you started): an empty square.
    #[default]
    None,
    Practised,
    /// Today, not practised yet: an outline.
    Today,
    /// Practised, and a surprise drop that day: a small gold dot.
    Drop,
}

/// Dots for the days you showed up. No streak number, no marks for missed days.
///
/// ```ignore
/// Calendar { days: app_days(), today_weekday: 3, note: theme.t("Every dot is a day you showed up.", "Ogni punto è un giorno in cui ci sei stato.") }
/// ```
#[component]
pub fn Calendar(
    // oldest first; the last one is today. Built by the parent from the app-day table.
    days: Vec<DayMark>,
    // columns, one per week, Monday at the top
    #[props(default = 12)] weeks: usize,
    // 0 = Monday ... 6 = Sunday, so today lands in the right row
    #[props(default = 6)] today_weekday: u8,
    #[props(default = Tone::Green)] tone: Tone,
    #[props(default)] size: Size,
    #[props(into)] note: Option<String>,
    on_day: Option<EventHandler<usize>>,
) -> Element {
    let theme = use_theme();
    let mut hovered = use_signal(|| None::<usize>);
    let c = theme.tone(tone);
    let gold = theme.tone(Tone::Gold).fill;

    let (cell, gap) = match size {
        Size::Sm => ("size-2.5 rounded-[3px]", "gap-1"),
        Size::Md => ("size-3.5 rounded", "gap-1.5"),
        Size::Lg => ("size-[18px] rounded-[5px]", "gap-1.5"),
    };

    // Lay the days out so today sits in its weekday row of the last column.
    let total = weeks.max(1) * 7;
    let after_today = 6 - (today_weekday.min(6) as usize); // future cells, left blank
    let visible = total - after_today;
    let start = days.len().saturating_sub(visible);
    let shown = &days[start..];
    let before = visible - shown.len(); // padding before your first day

    // (index into `days`, or None for padding / future; class)
    let mut cells: Vec<(Option<usize>, String, bool)> = Vec::with_capacity(total);
    for _ in 0..before {
        cells.push((None, format!("{cell} {}", theme.deep()), false));
    }
    for (offset, mark) in shown.iter().enumerate() {
        let index = start + offset;
        let look = match mark {
            DayMark::None => theme.deep().to_string(),
            DayMark::Practised | DayMark::Drop => c.fill.to_string(),
            DayMark::Today => format!("border-2 bg-transparent {}", c.border),
        };
        let grow = if hovered() == Some(index) { "scale-125" } else { "" };
        cells.push((Some(index), format!("relative transition-transform {cell} {look} {grow}"), *mark == DayMark::Drop));
    }
    for _ in 0..after_today {
        cells.push((None, format!("{cell} invisible"), false));
    }

    let practised = days
        .iter()
        .rev()
        .take(visible)
        .filter(|d| matches!(d, DayMark::Practised | DayMark::Drop))
        .count();
    let aria = format!(
        "{} {practised} / {visible}",
        theme.t("Days practised", "Giorni di pratica")
    );
    let muted = theme.muted();
    let cursor = if on_day.is_some() { "cursor-pointer" } else { "" };

    rsx! {
        div { class: "flex flex-col gap-3",
            div {
                class: "grid w-max grid-flow-col grid-rows-7 {gap} {cursor}",
                role: "img",
                "aria-label": "{aria}",
                for (i , (index , class , drop)) in cells.into_iter().enumerate() {
                    span {
                        key: "{i}",
                        class: "{class}",
                        onmouseenter: move |_| {
                            if index.is_some() {
                                hovered.set(index);
                            }
                        },
                        onclick: move |_| {
                            if let (Some(day), Some(h)) = (index, on_day) {
                                hovered.set(Some(day));
                                h.call(day);
                            }
                        },
                        if drop {
                            span { class: "absolute -top-0.5 -right-0.5 size-1.5 rounded-full {gold}" }
                        }
                    }
                }
            }
            if let Some(n) = note {
                p { class: "text-xs {muted}", "{n}" }
            }
        }
    }
}
