use dioxus::prelude::*;

use super::button::Button;
use super::glyphs::X;
use super::theme::{use_theme, Size, Tone};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum CardVariant {
    /// Surface colour with a thin border.
    #[default]
    Plain,
    /// A light wash of the tone with a tone border.
    Tinted,
    /// Transparent with a tone border.
    Outlined,
    /// A soft tone gradient over the surface.
    Gradient,
}

/// The workhorse. Player level, graduation, surprise drop, phrase of the day,
/// projection, "can do" list, hot deal, loot box, wishlist and tip box are all
/// one Card with a tone, a variant and different slots filled.
///
/// ```ignore
/// Card { tone: Tone::Gold, variant: CardVariant::Tinted, kicker: theme.t("Surprise drop", "Sorpresa"),
///        title: "Il faro di Positano · ep. 1", action_label: theme.t("Watch", "Guarda"),
///        on_action: move |_| open_episode() }
/// ```
#[component]
pub fn Card(
    #[props(default)] tone: Tone,
    #[props(default)] variant: CardVariant,
    #[props(default)] size: Size,
    // header slots
    icon: Option<Element>,
    #[props(into)] kicker: Option<String>,
    #[props(into)] title: Option<String>,
    #[props(into)] subtitle: Option<String>,
    badge: Option<Element>,
    // body
    #[props(default = VNode::empty())] children: Element,
    // footer action
    #[props(into)] action_label: Option<String>,
    action_icon: Option<Element>,
    action_tone: Option<Tone>,
    // instance state, owned by the parent
    #[props(default)] highlighted: bool,
    #[props(default)] disabled: bool,
    #[props(default)] action_loading: bool,
    // events
    onclick: Option<EventHandler<MouseEvent>>,
    on_action: Option<EventHandler<MouseEvent>>,
    on_dismiss: Option<EventHandler<()>>,
) -> Element {
    let theme = use_theme();
    let c = theme.tone(tone);

    let skin = match variant {
        CardVariant::Plain => format!("border {} {}", theme.surface(), theme.line()),
        CardVariant::Tinted => format!("border {} {}", c.wash, c.border),
        CardVariant::Outlined => format!("border bg-transparent {}", c.border),
        CardVariant::Gradient => format!("border {} {}", theme.surface(), c.border),
    };
    let style = if variant == CardVariant::Gradient { theme.gradient_style(tone) } else { String::new() };
    let (pad, radius, title_size) = match size {
        Size::Sm => ("p-3 gap-2", "rounded-2xl", "text-base"),
        Size::Md => ("p-4 gap-3", "rounded-[22px]", "text-lg"),
        Size::Lg => ("p-5 gap-4", "rounded-[26px]", "text-2xl"),
    };
    let ring = if highlighted { format!("ring-2 {}", c.ring) } else { String::new() };
    let dim = if disabled { "opacity-50" } else { "" };
    let press = if onclick.is_some() && !disabled { "cursor-pointer" } else { "" };
    let class = format!("relative flex flex-col {pad} {radius} {skin} {ring} {dim} {press}");

    let icon_box = format!("flex size-10 shrink-0 items-center justify-center rounded-xl {}", c.soft);
    let kicker_class = format!("text-[11px] font-bold uppercase tracking-wider {}", c.fg);
    let title_class = format!("font-extrabold leading-tight {title_size}");
    let muted = theme.muted();
    let has_header = icon.is_some()
        || kicker.is_some()
        || title.is_some()
        || subtitle.is_some()
        || badge.is_some()
        || on_dismiss.is_some();
    let button_tone = action_tone.unwrap_or(tone);
    let close_label = theme.t("Close", "Chiudi");

    let run_action = move |e: MouseEvent| {
        e.stop_propagation();
        if let Some(h) = on_action {
            h.call(e);
        }
    };

    rsx! {
        div {
            class: "{class}",
            style: "{style}",
            onclick: move |e| {
                if !disabled {
                    if let Some(h) = onclick {
                        h.call(e);
                    }
                }
            },

            if has_header {
                div { class: "flex items-start gap-3",
                    if let Some(i) = icon {
                        div { class: "{icon_box}", {i} }
                    }
                    div { class: "flex min-w-0 flex-1 flex-col gap-0.5",
                        if let Some(k) = kicker {
                            div { class: "{kicker_class}", "{k}" }
                        }
                        if let Some(t) = title {
                            div { class: "{title_class}", "{t}" }
                        }
                        if let Some(s) = subtitle {
                            div { class: "text-sm {muted}", "{s}" }
                        }
                    }
                    if let Some(b) = badge {
                        div { class: "shrink-0", {b} }
                    }
                    if let Some(dismiss) = on_dismiss {
                        button {
                            class: "shrink-0 rounded-full p-1 {muted}",
                            "aria-label": "{close_label}",
                            onclick: move |e| {
                                e.stop_propagation();
                                dismiss.call(());
                            },
                            X { class: "size-4" }
                        }
                    }
                }
            }

            {children}

            if let Some(label) = action_label {
                if let Some(ai) = action_icon {
                    Button {
                        label: label,
                        icon: ai,
                        tone: button_tone,
                        full_width: true,
                        disabled: disabled,
                        loading: action_loading,
                        onclick: run_action,
                    }
                } else {
                    Button {
                        label: label,
                        tone: button_tone,
                        full_width: true,
                        disabled: disabled,
                        loading: action_loading,
                        onclick: run_action,
                    }
                }
            }
        }
    }
}
