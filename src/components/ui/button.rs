use dioxus::prelude::*;

use super::theme::{use_theme, Size, Tone};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum ButtonVariant {
    #[default]
    Solid,
    Outline,
    Ghost,
}

/// One button for every press: text buttons, round speaker / mic buttons, "Practise it".
///
/// ```ignore
/// Button { label: theme.t("Practise it", "Esercitati"), tone: Tone::Green, full_width: true, onclick: move |_| start() }
/// Button { icon: rsx! { Volume2 { class: "size-5" } }, round: true, tone: Tone::Blue, active: playing(), aria_label: "Hear it" }
/// ```
#[component]
pub fn Button(
    #[props(into)] label: Option<String>,
    icon: Option<Element>,
    #[props(default)] variant: ButtonVariant,
    #[props(default = Tone::Gold)] tone: Tone,
    #[props(default)] size: Size,
    #[props(default)] round: bool,
    #[props(default)] full_width: bool,
    // instance state, owned by the parent
    #[props(default)] disabled: bool,
    #[props(default)] loading: bool,
    #[props(default)] active: bool,
    #[props(into)] aria_label: Option<String>,
    onclick: Option<EventHandler<MouseEvent>>,
) -> Element {
    let theme = use_theme();
    let c = theme.tone(tone);
    let mut pressed = use_signal(|| false);

    let look = match variant {
        ButtonVariant::Solid => c.solid.to_string(),
        ButtonVariant::Outline => format!("border bg-transparent {} {}", c.border, c.fg),
        ButtonVariant::Ghost => format!("bg-transparent {}", c.fg),
    };
    let (height, pad, text, width) = match size {
        Size::Sm => ("h-9", "px-3", "text-sm", "w-9"),
        Size::Md => ("h-12", "px-4", "text-[15px]", "w-12"),
        Size::Lg => ("h-16", "px-5", "text-base", "w-16"),
    };
    let shape = if round { format!("{width} rounded-full") } else { format!("{pad} rounded-[14px]") };
    let ring = if active { format!("ring-4 {}", c.ring) } else { String::new() };
    let press = if pressed() && !disabled && !loading { "scale-95" } else { "" };
    let dim = if disabled { "opacity-40 cursor-not-allowed" } else { "" };
    let full = if full_width { "w-full" } else { "" };
    let class = format!(
        "inline-flex shrink-0 items-center justify-center gap-2 font-bold transition {height} {text} {shape} {look} {ring} {press} {dim} {full}"
    );
    let aria = aria_label.clone().or_else(|| label.clone()).unwrap_or_default();

    let leading: Option<Element> = if loading {
        Some(rsx! {
            span { class: "size-4 animate-spin rounded-full border-2 border-current border-t-transparent" }
        })
    } else {
        icon
    };

    rsx! {
        button {
            class: "{class}",
            disabled: disabled || loading,
            "aria-label": "{aria}",
            onmousedown: move |_| pressed.set(true),
            onmouseup: move |_| pressed.set(false),
            onmouseleave: move |_| pressed.set(false),
            ontouchstart: move |_| pressed.set(true),
            ontouchend: move |_| pressed.set(false),
            onclick: move |e| {
                if !disabled && !loading {
                    if let Some(h) = onclick {
                        h.call(e);
                    }
                }
            },
            if let Some(l) = leading {
                {l}
            }
            if let Some(text) = label {
                span { "{text}" }
            }
        }
    }
}
