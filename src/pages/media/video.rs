//! Media → Video: paste a link to add a video, your videos, and a player.
//! YouTube links play in the embedded YouTube player; other links open in the
//! browser. Experimental: if the embedded player shows an error on your phone,
//! "Open in YouTube" always works.

use dioxus::prelude::*;
use icons::{ExternalLink, Film, Link, Pencil, Plus, Trash2};

use super::VideoItem;
use crate::app_data::use_app_data;
use crate::components::*;
use crate::library;
use crate::store;

/// Put a number into a translated line such as "Your videos · {n}".
fn fill(template: &str, n: u32) -> String {
    template.replace("{n}", &n.to_string())
}

fn thumbnail(video: &VideoItem) -> Option<String> {
    library::youtube_id(&video.location).map(|id| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
}

#[component]
pub fn VideoPage() -> Element {
    let theme = use_theme();
    let data = use_app_data();
    let mut watching = use_signal(|| None::<String>);
    let mut adding = use_signal(|| false);
    let mut link = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut notice = use_signal(|| None::<String>);

    if let Some(video_id) = watching() {
        return rsx! {
            VideoPlayer {
                video_id,
                on_close: move |_| {
                    watching.set(None);
                    data.refresh_after_media();
                },
            }
        };
    }

    let videos = data.videos.read().clone();
    let count = videos.len() as u32;
    let add_label = if adding() { theme.t("Cancel") } else { theme.t("Add video") };

    let mut save = move || {
        let url = link();
        let title = name();
        let title = title.trim();
        let title = if title.is_empty() { None } else { Some(title) };
        match store::write(|tx| library::add_video_link(tx, &url, title)) {
            Some(Some(_)) => {
                link.set(String::new());
                name.set(String::new());
                adding.set(false);
                notice.set(Some(theme.t("Video added").to_string()));
                data.refresh_after_media();
            }
            Some(None) => notice.set(Some(theme.t("That doesn't look like a link.").to_string())),
            None => notice.set(Some(theme.t("Could not save the video.").to_string())),
        }
    };

    let input_class = format!(
        "w-full h-12 rounded-2xl border px-4 text-sm outline-none {} {} {}",
        theme.deep(),
        theme.line(),
        theme.text()
    );

    rsx! {
        div { class: "flex flex-col gap-4",
            div { class: "flex items-center justify-between gap-3",
                h2 { class: "font-bold", {fill(theme.t("Your videos · {n}"), count)} }
                Button {
                    label: add_label,
                    icon: rsx! { Plus { class: "size-4" } },
                    variant: ButtonVariant::Outline,
                    size: Size::Sm,
                    onclick: move |_| adding.set(!adding()),
                }
            }

            if adding() {
                Card {
                    icon: rsx! { Link { class: "size-5" } },
                    title: theme.t("Paste a link"),
                    subtitle: theme.t("YouTube links play here. Other links open in your browser."),
                    div { class: "flex flex-col gap-2 mt-3",
                        input {
                            class: input_class.clone(),
                            r#type: "url",
                            placeholder: "https://youtube.com/watch?v=…",
                            value: link(),
                            oninput: move |e| link.set(e.value()),
                        }
                        input {
                            class: input_class,
                            r#type: "text",
                            placeholder: theme.t("Title (optional)"),
                            value: name(),
                            oninput: move |e| name.set(e.value()),
                        }
                        Button {
                            label: theme.t("Add"),
                            full_width: true,
                            disabled: link().trim().is_empty(),
                            onclick: move |_| save(),
                        }
                    }
                }
            }

            if let Some(line) = notice() {
                Card {
                    tone: Tone::Green,
                    variant: CardVariant::Tinted,
                    size: Size::Sm,
                    title: line,
                    on_dismiss: move |_| notice.set(None),
                }
            }

            if videos.is_empty() && !adding() {
                Card {
                    icon: rsx! { Film { class: "size-5" } },
                    title: theme.t("No videos yet"),
                    subtitle: theme.t("Add a link to an Italian video to watch it here."),
                }
            }

            div { class: "grid grid-cols-2 gap-3",
                for video in videos {
                    VideoTile { video, on_open: move |id: String| watching.set(Some(id)) }
                }
            }
        }
    }
}

#[component]
fn VideoTile(video: VideoItem, on_open: EventHandler<String>) -> Element {
    let meta = video.site.clone().unwrap_or_default();
    let id = video.id.clone();

    match (thumbnail(&video), video.progress) {
        (Some(image), Some(progress)) => rsx! {
            MediaCard { image, title: video.title.clone(), meta, progress, onclick: move |_| on_open.call(id.clone()) }
        },
        (Some(image), None) => rsx! {
            MediaCard { image, title: video.title.clone(), meta, onclick: move |_| on_open.call(id.clone()) }
        },
        (None, _) => rsx! {
            MediaCard { tone: Tone::Purple, title: video.title.clone(), meta, onclick: move |_| on_open.call(id.clone()) }
        },
    }
}

// ─── Player ────────────────────────────────────────────────────────────────

/// Full screen: the embedded player (YouTube) or an Open button (other sites),
/// plus rename and delete.
#[component]
fn VideoPlayer(video_id: String, on_close: EventHandler<()>) -> Element {
    let theme = use_theme();
    let data = use_app_data();
    let id = video_id.clone();
    use_hook(move || store::write(|tx| library::touch_video(tx, &id)));
    let mut renaming = use_signal(|| false);
    let mut new_title = use_signal(String::new);
    let mut confirm_delete = use_signal(|| false);

    let Some(video) = data.videos.read().iter().find(|v| v.id == video_id).cloned() else {
        return rsx! {};
    };
    let embed = library::youtube_id(&video.location).map(|yt| {
        format!("https://www.youtube.com/embed/{yt}?playsinline=1&rel=0&modestbranding=1")
    });
    let open_label = if embed.is_some() { theme.t("Open in YouTube") } else { theme.t("Open in browser") };
    let delete_label = if confirm_delete() { theme.t("Tap again to delete") } else { theme.t("Delete video") };
    let delete_tone = if confirm_delete() { Tone::Coral } else { Tone::Neutral };
    let site = video.site.clone().unwrap_or_default();
    let input_class = format!(
        "flex-1 h-11 rounded-xl border px-3 text-sm outline-none {} {} {}",
        theme.deep(),
        theme.line(),
        theme.text()
    );
    let open_class = format!(
        "h-11 rounded-xl border flex items-center justify-center gap-2 text-sm font-bold {} {}",
        theme.line(),
        theme.text()
    );
    let (id_rename, id_delete) = (video.id.clone(), video.id.clone());
    let current_title = video.title.clone();

    rsx! {
        div { class: format!("fixed inset-0 z-50 overflow-y-auto {} {}", theme.bg(), theme.text()),
            ScreenHeader {
                title: video.title.clone(),
                kicker: site,
                size: Size::Sm,
                sticky: true,
                on_back: move |_| on_close.call(()),
            }
            div { class: "px-4 pb-28 flex flex-col gap-4",
                if let Some(src) = embed {
                    div { class: "relative w-full overflow-hidden rounded-2xl bg-black", style: "aspect-ratio: 16 / 9",
                        iframe {
                            class: "absolute inset-0 w-full h-full",
                            src: src,
                            title: video.title.clone(),
                            "allow": "autoplay; encrypted-media; picture-in-picture; fullscreen",
                            "allowfullscreen": "true",
                            "referrerpolicy": "strict-origin",
                            "frameborder": "0",
                        }
                    }
                } else {
                    Card {
                        icon: rsx! { ExternalLink { class: "size-5" } },
                        title: theme.t("This link opens in your browser"),
                    }
                }

                a { class: open_class, href: video.location.clone(), target: "_blank", rel: "noopener",
                    ExternalLink { class: "size-4" }
                    {open_label}
                }

                if renaming() {
                    div { class: "flex gap-2",
                        input {
                            class: input_class,
                            r#type: "text",
                            value: new_title(),
                            oninput: move |e| new_title.set(e.value()),
                        }
                        Button {
                            label: theme.t("Save"),
                            disabled: new_title().trim().is_empty(),
                            onclick: move |_| {
                                let title = new_title();
                                store::write(|tx| library::rename_video(tx, &id_rename, &title));
                                renaming.set(false);
                                data.refresh_after_media();
                            },
                        }
                    }
                } else {
                    Button {
                        label: theme.t("Rename"),
                        icon: rsx! { Pencil { class: "size-4" } },
                        variant: ButtonVariant::Outline,
                        full_width: true,
                        onclick: move |_| {
                            new_title.set(current_title.clone());
                            renaming.set(true);
                        },
                    }
                }

                Button {
                    label: delete_label,
                    icon: rsx! { Trash2 { class: "size-4" } },
                    variant: ButtonVariant::Ghost,
                    tone: delete_tone,
                    full_width: true,
                    onclick: move |_| {
                        if !confirm_delete() {
                            confirm_delete.set(true);
                            return;
                        }
                        store::write(|tx| library::delete_video(tx, &id_delete));
                        on_close.call(());
                    },
                }
            }
        }
    }
}
