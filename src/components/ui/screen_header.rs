use dioxus::prelude::*;

use super::glyphs::ChevronLeft;
use super::theme::{use_theme, Size, Tone};

/// The top of a screen: optional back arrow, kicker, title, subtitle, and a
/// slot on the right for coins or the settings gear.
///
/// ```ignore
/// ScreenHeader { title: theme.t("Vault", "Cassaforte"), size: Size::Lg,
///                trailing: rsx! { Pill { label: "", value: "1,240", tone: Tone::Gold } } }
/// ScreenHeader { title: "Chat", kicker: theme.t("Practice", "Pratica"), size: Size::Sm, on_back: move |_| go_back() }
/// ```
#[component]
pub fn ScreenHeader(
    #[props(into)] title: String,
    #[props(into)] subtitle: Option<String>,
    #[props(into)] kicker: Option<String>,
    trailing: Option<Element>,
    #[props(default)] tone: Tone,
    #[props(default)] size: Size,
    #[props(default)] sticky: bool,
    // instance state, owned by the screen
    #[props(default)] scrolled: bool,
    on_back: Option<EventHandler<()>>,
) -> Element {
    let theme = use_theme();
    let c = theme.tone(tone);

    // a sticky large title shrinks once the screen has scrolled
    let size = if sticky && scrolled && size == Size::Lg { Size::Md } else { size };
    let title_class = match size {
        Size::Sm => "text-[17px] font-bold text-center",
        Size::Md => "text-2xl font-extrabold",
        Size::Lg => "text-[32px] font-extrabold leading-tight",
    };
    let place = if sticky { format!("sticky top-0 z-20 {}", theme.bg()) } else { String::new() };
    let edge = if sticky && scrolled { format!("border-b {}", theme.line()) } else { String::new() };
    let class = format!("flex items-center gap-3 px-5 py-3 transition-all {place} {edge}");
    let kicker_class = format!("text-xs font-bold uppercase tracking-wider {}", c.fg);
    let muted = theme.muted();
    let back_label = theme.t("Back", "Indietro");
    let centred = size == Size::Sm;
    let text_align = if centred { "items-center" } else { "items-start" };

    let spacer = || rsx! {
        span { class: "size-10 shrink-0" }
    };
    // back button, or a spacer that keeps a centred title in the middle
    let left: Element = match on_back {
        Some(back) => rsx! {
            button {
                class: "-ml-2 flex size-10 shrink-0 items-center justify-center rounded-full",
                "aria-label": "{back_label}",
                onclick: move |_| back.call(()),
                ChevronLeft { class: "size-6" }
            }
        },
        None if centred => spacer(),
        None => VNode::empty(),
    };
    let right: Element = match trailing {
        Some(t) => rsx! {
            div { class: "flex shrink-0 items-center gap-2", {t} }
        },
        None if centred => spacer(),
        None => VNode::empty(),
    };

    rsx! {
        header { class: "{class}",
            {left}
            div { class: "flex min-w-0 flex-1 flex-col {text_align}",
                if let Some(k) = kicker {
                    span { class: "{kicker_class}", "{k}" }
                }
                h1 { class: "{title_class}", "{title}" }
                if let Some(s) = subtitle {
                    span { class: "text-sm {muted}", "{s}" }
                }
            }
            {right}
        }
    }
}
