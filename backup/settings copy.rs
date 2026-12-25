use dioxus::prelude::*;
use icons::X;

use crate::state::*; // Language, use_settings

// ---------- edge-swipe drawer ----------

/// How far (in px) a finger must travel to open or close the drawer.
const SWIPE_DISTANCE: f64 = 50.0;

/// x position of the first finger in a touch event.
fn touch_x(e: &TouchEvent) -> Option<f64> {
    e.touches().first().map(|t| t.client_coordinates().x)
}

#[component]
pub fn SettingsDrawer() -> Element {
    let mut open = use_signal(|| false);
    let mut settings = use_settings();
    let mut start_x = use_signal(|| None::<f64>);

    // colours for the current theme
    let dark = settings().dark_mode;
    let (panel, border, chip) = if dark {
        ("bg-gray-800 text-white", "border-gray-700", "bg-gray-700 text-gray-200")
    } else {
        ("bg-white text-black", "border-gray-200", "bg-gray-200 text-black")
    };
    let slide = if open() { "translate-x-0" } else { "translate-x-full" };

    rsx! {
        // strip along the right edge: swipe left from here (or click it) to open
        if !open() {
            div {
                class: "fixed top-0 right-0 z-40 h-full w-5 touch-none cursor-pointer flex items-center justify-end",
                ontouchstart: move |e| start_x.set(touch_x(&e)),
                ontouchmove: move |e| {
                    if let (Some(start), Some(x)) = (start_x(), touch_x(&e)) {
                        if start - x > SWIPE_DISTANCE {
                            open.set(true);
                            start_x.set(None);
                        }
                    }
                },
                ontouchend: move |_| start_x.set(None),
                // mouse fallback for desktop / web
                onclick: move |_| open.set(true),

                // small visible handle so you know where to swipe
                div { class: if dark { "h-16 w-1.5 mr-1 rounded-full bg-gray-500" } else { "h-16 w-1.5 mr-1 rounded-full bg-gray-300" } }
            }
        }

        // dark backdrop, tap to close
        div {
            class: if open() { "fixed inset-0 z-40 bg-black/40 transition-opacity opacity-100" } else { "fixed inset-0 z-40 bg-black/40 transition-opacity opacity-0 pointer-events-none" },
            onclick: move |_| open.set(false),
        }

        // the drawer: swipe right on it to close
        aside {
            class: "fixed top-0 right-0 z-50 h-full w-80 max-w-[85%] shadow-xl transition-transform duration-300 {panel} {slide}",
            ontouchstart: move |e| start_x.set(touch_x(&e)),
            ontouchmove: move |e| {
                if let (Some(start), Some(x)) = (start_x(), touch_x(&e)) {
                    if x - start > SWIPE_DISTANCE {
                        open.set(false);
                        start_x.set(None);
                    }
                }
            },
            ontouchend: move |_| start_x.set(None),

            div { class: "flex items-center justify-between p-4 border-b {border}",
                h2 { class: "text-lg font-semibold", "Settings" }
                button { onclick: move |_| open.set(false),
                    X { class: "size-5" }
                }
            }

            div { class: "p-4 space-y-6",
                label { class: "flex items-center justify-between",
                    span { "Dark mode" }
                    input {
                        r#type: "checkbox",
                        checked: dark,
                        onchange: move |e| settings.write().dark_mode = e.checked(),
                    }
                }

                div { class: "space-y-2",
                    span { "Language" }
                    div { class: "flex gap-2",
                        for (lang , name) in [(Language::English, "English"), (Language::Italian, "Italiano")] {
                            button {
                                class: if settings().language == lang { "px-3 py-1 rounded bg-green-600 text-white".to_string() } else { format!("px-3 py-1 rounded {chip}") },
                                onclick: move |_| settings.write().language = lang,
                                "{name}"
                            }
                        }
                    }
                }
            }
        }
    }
}