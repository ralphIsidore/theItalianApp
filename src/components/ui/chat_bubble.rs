use dioxus::prelude::*;

use super::glyphs::{Check, Clock, Volume2};
use super::theme::{use_theme, Size, Tone};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Side {
    /// The character, on the left.
    #[default]
    Them,
    /// You, on the right.
    You,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpeechScore {
    Green,
    Amber,
    Red,
}

/// One message in Chat practice. The character's line and your spoken reply
/// are the same bubble with `side` flipped.
///
/// ```ignore
/// ChatBubble { text: "Ciao! Cosa prendi?", avatar: "G", on_hear: move |_| play(0) }
/// ChatBubble { side: Side::You, text: "Un caffè, per favore.", score: SpeechScore::Green }
/// ```
#[component]
pub fn ChatBubble(
    #[props(default)] side: Side,
    #[props(into)] text: Option<String>,
    // replaces text, e.g. a Sentence with a new word underlined
    content: Option<Element>,
    #[props(into)] avatar: Option<String>,
    #[props(default = Tone::Coral)] avatar_tone: Tone,
    #[props(default = Tone::Green)] tone: Tone,
    #[props(default)] size: Size,
    // instance state, owned by the parent
    score: Option<SpeechScore>,
    #[props(into)] score_note: Option<String>,
    #[props(default)] pending: bool,
    #[props(default)] playing: bool,
    on_hear: Option<EventHandler<()>>,
    on_slow: Option<EventHandler<()>>,
) -> Element {
    let theme = use_theme();
    let you = side == Side::You;
    let c = theme.tone(tone);

    let (text_size, max_w) = match size {
        Size::Sm => ("text-[13px]", "max-w-[220px]"),
        Size::Md => ("text-[15px]", "max-w-[250px]"),
        Size::Lg => ("text-[17px]", "max-w-[300px]"),
    };
    let skin = if you {
        format!("rounded-[18px] rounded-br-md border {} {}", c.wash, c.border)
    } else {
        format!("rounded-[18px] rounded-bl-md border {} {}", theme.surface(), theme.line())
    };
    let bubble = format!("flex flex-col gap-2 px-3.5 py-3 leading-relaxed {max_w} {text_size} {skin}");
    let row = if you { "flex justify-end" } else { "flex items-end gap-2" };
    let avatar_class = format!(
        "flex size-8 shrink-0 items-center justify-center rounded-full text-sm font-extrabold {}",
        theme.tone(avatar_tone).soft
    );

    let score_line = score.map(|s| {
        let (score_tone, default_note) = match s {
            SpeechScore::Green => (Tone::Green, theme.t("Green · counts toward mastery", "Verde · conta per la padronanza")),
            SpeechScore::Amber => (Tone::Gold, theme.t("Close · try once more", "Quasi · riprova ancora")),
            SpeechScore::Red => (Tone::Coral, theme.t("Try again", "Riprova")),
        };
        let note = score_note.clone().unwrap_or_else(|| default_note.to_string());
        let colour = theme.tone(score_tone).fg;
        (format!("flex items-center gap-1.5 text-[11px] font-bold {colour}"), note, s == SpeechScore::Green)
    });

    let hear_colour = if playing { c.fg } else { theme.muted() };
    let slow_colour = theme.muted();
    let hear_label = theme.t("Hear it", "Ascolta");
    let slow_label = theme.t("Slower", "Più lento");
    let show_tools = !you && (on_hear.is_some() || on_slow.is_some());

    let body: Element = if pending {
        rsx! {
            span { class: "flex h-5 items-center gap-1 opacity-60",
                span { class: "size-1.5 animate-bounce rounded-full bg-current" }
                span { class: "size-1.5 animate-bounce rounded-full bg-current [animation-delay:150ms]" }
                span { class: "size-1.5 animate-bounce rounded-full bg-current [animation-delay:300ms]" }
            }
        }
    } else {
        match (content, text) {
            (Some(el), _) => el,
            (None, Some(t)) => rsx! {
                span { "{t}" }
            },
            (None, None) => VNode::empty(),
        }
    };

    rsx! {
        div { class: "{row}",
            if !you {
                if let Some(letter) = avatar {
                    div { class: "{avatar_class}", "{letter}" }
                }
            }
            div { class: "{bubble}",
                {body}
                if let Some((class, note, is_green)) = score_line {
                    div { class: "{class}",
                        if is_green {
                            Check { class: "size-3.5" }
                        }
                        "{note}"
                    }
                }
                if show_tools {
                    div { class: "flex gap-3",
                        if let Some(h) = on_hear {
                            button {
                                class: "{hear_colour}",
                                "aria-label": "{hear_label}",
                                onclick: move |_| h.call(()),
                                Volume2 { class: "size-4" }
                            }
                        }
                        if let Some(h) = on_slow {
                            button {
                                class: "{slow_colour}",
                                "aria-label": "{slow_label}",
                                onclick: move |_| h.call(()),
                                Clock { class: "size-4" }
                            }
                        }
                    }
                }
            }
        }
    }
}
