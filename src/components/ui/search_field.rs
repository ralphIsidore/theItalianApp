use dioxus::prelude::*;

use super::glyphs::{Search, X};
use super::theme::{use_theme, Size, Tone};

/// The Vault search box. Controlled: the parent holds the text in a signal,
/// so it can also clear it or fill it from a tapped word.
///
/// ```ignore
/// let mut query = use_signal(String::new);
/// SearchField { value: query(), on_input: move |q| query.set(q) }
/// ```
#[component]
pub fn SearchField(
    #[props(into)] value: String,
    // falls back to "Search" / "Cerca"
    #[props(into)] placeholder: Option<String>,
    #[props(default = Tone::Gold)] tone: Tone,
    #[props(default)] size: Size,
    // e.g. a Pill "EN · 2 left" for lifeline searches
    trailing: Option<Element>,
    #[props(default)] autofocus: bool,
    // instance state, owned by the parent
    #[props(default)] disabled: bool,
    #[props(default)] loading: bool,
    #[props(into)] error: Option<String>,
    on_input: EventHandler<String>,
    on_submit: Option<EventHandler<String>>,
    on_clear: Option<EventHandler<()>>,
) -> Element {
    let theme = use_theme();
    let mut focused = use_signal(|| false);
    let c = theme.tone(tone);
    let coral = theme.tone(Tone::Coral);

    let height = match size {
        Size::Sm => "h-9 text-sm",
        Size::Md => "h-12 text-[15px]",
        Size::Lg => "h-14 text-base",
    };
    let edge = if error.is_some() {
        coral.border
    } else if focused() {
        c.border
    } else {
        theme.line()
    };
    let dim = if disabled { "opacity-50" } else { "" };
    let class = format!(
        "flex w-full items-center gap-2 rounded-2xl border px-3.5 transition-colors {height} {} {edge} {dim}",
        theme.surface()
    );
    let muted = theme.muted();
    let placeholder = placeholder.unwrap_or_else(|| theme.t("Search", "Cerca").to_string());
    let clear_label = theme.t("Clear", "Cancella");
    let has_text = !value.is_empty();
    let submit_value = value.clone();
    let error_class = format!("mt-1.5 text-xs {}", coral.fg);

    rsx! {
        div { class: "flex w-full flex-col",
            label { class: "{class}",
                if loading {
                    span { class: "size-[18px] shrink-0 animate-spin rounded-full border-2 border-current border-t-transparent {muted}" }
                } else {
                    span { class: "shrink-0 {muted}", Search { class: "size-[18px]" } }
                }
                input {
                    class: "min-w-0 flex-1 bg-transparent outline-none",
                    r#type: "search",
                    value: "{value}",
                    placeholder: "{placeholder}",
                    "aria-label": "{placeholder}",
                    autocapitalize: "off",
                    spellcheck: "false",
                    autofocus: autofocus,
                    disabled: disabled,
                    onfocus: move |_| focused.set(true),
                    onblur: move |_| focused.set(false),
                    oninput: move |e| on_input.call(e.value()),
                    onkeydown: move |e| {
                        if e.key().to_string() == "Enter" {
                            if let Some(h) = on_submit {
                                h.call(submit_value.clone());
                            }
                        }
                    },
                }
                if let Some(t) = trailing {
                    span { class: "shrink-0", {t} }
                }
                if has_text {
                    button {
                        class: "flex size-6 shrink-0 items-center justify-center rounded-full {muted}",
                        "aria-label": "{clear_label}",
                        onclick: move |_| match on_clear {
                            Some(h) => h.call(()),
                            None => on_input.call(String::new()),
                        },
                        X { class: "size-4" }
                    }
                }
            }
            if let Some(msg) = error {
                span { class: "{error_class}", "{msg}" }
            }
        }
    }
}
