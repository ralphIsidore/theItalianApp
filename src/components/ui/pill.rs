use dioxus::prelude::*;

use super::theme::{use_theme, Size, Tone};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum PillVariant {
    #[default]
    Soft,
    Solid,
    Outline,
}

/// One small rounded label: filter chips, status badges ("Holding"), the coin
/// count, the Voice / Reading / Ear stat chips.
/// With `onclick` it's a tappable chip (a button); without, a plain badge.
///
/// ```ignore
/// Pill { label: theme.t("Holding", "In possesso"), tone: Tone::Gold }
/// Pill { label: "", value: "1,240", icon: rsx! { Coins { class: "size-3.5" } }, tone: Tone::Gold }
/// Pill { label: "Nouns", selected: filter() == 0, onclick: move |_| filter.set(0) }
/// ```
#[component]
pub fn Pill(
    #[props(into)] label: String,
    #[props(into)] value: Option<String>,
    icon: Option<Element>,
    #[props(default)] variant: PillVariant,
    #[props(default)] tone: Tone,
    #[props(default)] size: Size,
    // instance state, owned by the parent
    #[props(default)] selected: bool,
    count: Option<u32>,
    #[props(default)] disabled: bool,
    onclick: Option<EventHandler<MouseEvent>>,
) -> Element {
    let theme = use_theme();
    let c = theme.tone(tone);

    let look = if selected {
        c.solid.to_string()
    } else {
        match variant {
            PillVariant::Soft => c.soft.to_string(),
            PillVariant::Solid => c.solid.to_string(),
            PillVariant::Outline => format!("border bg-transparent {} {}", c.border, c.fg),
        }
    };
    let sizing = match size {
        Size::Sm => "h-[22px] px-2 text-[11px]",
        Size::Md => "h-[30px] px-2.5 text-[13px]",
        Size::Lg => "h-[38px] px-3 text-[15px]",
    };
    let dim = if disabled { "opacity-40" } else { "" };
    let class = format!("inline-flex shrink-0 items-center gap-1.5 rounded-full font-medium whitespace-nowrap {sizing} {look} {dim}");
    let counter = format!(
        "ml-0.5 flex h-[18px] min-w-[18px] items-center justify-center rounded-full px-1 text-[10px] font-extrabold {}",
        theme.counter()
    );
    let count = count.filter(|n| *n > 0);

    let inner = rsx! {
        if let Some(i) = icon {
            {i}
        }
        if !label.is_empty() {
            span { "{label}" }
        }
        if let Some(v) = value {
            b { class: "font-bold", "{v}" }
        }
        if let Some(n) = count {
            span { class: "{counter}", "{n}" }
        }
    };

    match onclick {
        Some(handler) => rsx! {
            button {
                class: "{class}",
                disabled: disabled,
                "aria-pressed": "{selected}",
                onclick: move |e| handler.call(e),
                {inner}
            }
        },
        None => rsx! {
            span { class: "{class}", {inner} }
        },
    }
}
