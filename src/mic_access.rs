//! Asking for the microphone.
//!
//! `MicAccess` is a card that explains why the app needs the microphone, with
//! "Allow microphone" (Android's own dialog) and "Open app settings" (this
//! app's page in Settings, for when the dialog no longer shows). It checks
//! once a second and calls `on_allowed` as soon as the switch is on.
//!
//! `MicWelcome` shows that card over the app on first launch, once. Both
//! live here, at the top of src, so main.rs and any page can use them.

use dioxus::prelude::*;
use icons::Mic;

use crate::components::*;
use crate::permissions;

/// Is the first-launch microphone card up? Starts true on a first launch
/// with the mic off. The model setup pop-up waits until it's gone.
pub static MIC_WELCOME_OPEN: GlobalSignal<bool> =
    Signal::global(|| !permissions::mic_prompt_seen() && !permissions::mic_allowed());

/// Watches the microphone permission: true once it's on. Checks once a
/// second, so coming back from Settings updates it by itself.
fn use_mic_allowed() -> Signal<bool> {
    let mut allowed = use_signal(permissions::mic_allowed);
    use_hook(move || {
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<bool>();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            // stops when the card is gone and nobody is listening
            if tx.unbounded_send(permissions::mic_allowed()).is_err() {
                break;
            }
        });
        spawn(async move {
            use futures_util::StreamExt;
            while let Some(now) = rx.next().await {
                if now != *allowed.peek() {
                    allowed.set(now);
                }
            }
        });
    });
    allowed
}

#[component]
pub fn MicAccess(
    // called once the microphone is allowed
    on_allowed: Option<EventHandler<()>>,
    // "Not now": shown only when this is set
    on_skip: Option<EventHandler<()>>,
) -> Element {
    let theme = use_theme();
    let allowed = use_mic_allowed();
    let mut asked = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);

    // tell the parent once, when it turns on
    let mut told = use_signal(|| false);
    use_effect(move || {
        if allowed() && !*told.peek() {
            told.set(true);
            if let Some(h) = on_allowed {
                h.call(());
            }
        }
    });

    if allowed() {
        return rsx! {};
    }

    let open_settings = move |_: MouseEvent| {
        if let Err(e) = permissions::open_app_settings() {
            error.set(Some(e));
        }
    };
    let ask = move |_: MouseEvent| {
        // Android shows its dialog the first time or two; after that only
        // Settings works, so a second tap goes straight there
        let result = if asked() { permissions::open_app_settings() } else { permissions::ask_for_mic() };
        asked.set(true);
        if result.is_err() {
            if let Err(e) = permissions::open_app_settings() {
                error.set(Some(e));
            }
        }
    };

    let hint = if asked() {
        theme.t("No pop-up? Open app settings, tap Permissions, then Microphone, and choose Allow.")
    } else {
        theme.t("This app teaches you by speaking first. It only listens while you practise, and your voice never leaves your phone.")
    };

    rsx! {
        Card {
            tone: Tone::Coral,
            icon: rsx! { Mic { class: "size-5" } },
            kicker: theme.t("Microphone"),
            title: theme.t("Let the app hear you"),
            subtitle: hint,
            div { class: "flex flex-col gap-2 pt-3",
                Button {
                    label: theme.t("Allow microphone"),
                    icon: rsx! { Mic { class: "size-4" } },
                    tone: Tone::Green,
                    full_width: true,
                    onclick: ask,
                }
                Button {
                    label: theme.t("Open app settings"),
                    variant: ButtonVariant::Outline,
                    tone: Tone::Blue,
                    full_width: true,
                    onclick: open_settings,
                }
                if let Some(skip) = on_skip {
                    button {
                        class: format!("py-2 text-sm opacity-70 {}", theme.text()),
                        onclick: move |_| skip.call(()),
                        {theme.t("Not now")}
                    }
                }
                if let Some(e) = error() {
                    p { class: "text-xs opacity-70", {e} }
                }
            }
        }
    }
}

/// The first-launch microphone screen: shown once, over the app, until the
/// microphone is on or the learner taps "Not now". Speaking asks again on its
/// own page.
#[component]
pub fn MicWelcome() -> Element {
    if !MIC_WELCOME_OPEN() {
        return rsx! {};
    }
    let done = move |_: ()| {
        permissions::mark_mic_prompt_seen();
        *MIC_WELCOME_OPEN.write() = false;
    };
    rsx! {
        div { class: "fixed inset-0 z-50 flex items-end justify-center bg-black/60 p-4 pb-8",
            div { class: "w-full max-w-md",
                MicAccess { on_allowed: done, on_skip: done }
            }
        }
    }
}
