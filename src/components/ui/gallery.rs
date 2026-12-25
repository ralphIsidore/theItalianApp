//! Every ui component in every state, on one scrolling page.
//! Drop `ComponentGallery {}` into any screen to look at them, then flip
//! dark mode and language in the settings drawer to see them follow.

use dioxus::prelude::*;

use super::*;
use crate::components::Calender; // components/calender.rs
use super::glyphs::{BookOpen, Coins, Film, Gift, Heart, Mic, Music, Plus, Upload, Volume2, Zap};

#[component]
pub fn ComponentGallery() -> Element {
    let theme = use_theme();
    let muted = theme.muted();

    // local state, only so the demos are interactive
    let mut chip = use_signal(|| 0usize);
    let mut playing = use_signal(|| false);
    let mut recording = use_signal(|| false);
    let mut query = use_signal(String::new);
    let mut picked_word = use_signal(|| None::<usize>);

    let sample: Vec<f32> = (0..40)
        .map(|i| (((i as f32) * 0.45).sin() * ((i as f32) * 0.13).cos()).abs() * 0.85 + 0.1)
        .collect();
    let mine: Vec<f32> = (0..40)
        .map(|i| (((i as f32) * 0.45 + 0.35).sin() * ((i as f32) * 0.13).cos()).abs() * 0.85 + 0.1)
        .collect();
    // sample practice hours for the Calender demo: mornings, lunch, evenings, weekend late mornings
    let hours: Vec<u32> = (0..168)
        .map(|i| {
            let (day, hour) = (i / 24, i % 24);
            match hour {
                7 | 8 => 3,
                12 | 13 => 2,
                19..=21 => 5,
                9..=11 if day >= 5 => 4,
                _ => 0,
            }
        })
        .collect();

    let mut scored = words_from("Dov'è il bagno, per favore?");
    scored[0].state = WordState::Good;
    scored[1].state = WordState::Good;
    scored[2].state = WordState::Close;
    scored[3].state = WordState::Good;
    scored[4].state = WordState::Miss;
    let lyric = vec![
        Word::new("cammino", WordState::Plain),
        Word::new("piano", WordState::Plain),
        Word::new("col", WordState::Plain),
        Word::new("cuore", WordState::Gap),
    ];
    let mut example = words_from("Prendo un caffè, grazie.");
    example[2].state = WordState::Highlight;

    let section = format!("pt-6 text-xs font-bold uppercase tracking-wider {muted}");

    rsx! {
        div { class: "mx-auto flex max-w-md flex-col gap-4 p-4 pb-24",

            // ---------- Button ----------
            h2 { class: "{section}", "Button" }
            div { class: "flex flex-wrap gap-2",
                for tone in Tone::ALL {
                    Button {
                        label: format!("{tone:?}"),
                        tone,
                        size: Size::Sm,
                    }
                }
            }
            div { class: "flex flex-wrap items-center gap-2",
                Button { label: "Solid" }
                Button { label: "Outline", variant: ButtonVariant::Outline }
                Button { label: "Ghost", variant: ButtonVariant::Ghost }
                Button { label: "Loading", loading: true }
                Button { label: "Disabled", disabled: true }
            }
            div { class: "flex items-center gap-3",
                Button {
                    icon: rsx! {
                        Volume2 { class: "size-5" }
                    },
                    round: true,
                    tone: Tone::Blue,
                    active: playing(),
                    aria_label: "Hear it",
                    onclick: move |_| playing.set(!playing()),
                }
                Button {
                    icon: rsx! {
                        Mic { class: "size-7" }
                    },
                    round: true,
                    size: Size::Lg,
                    tone: Tone::Coral,
                    active: recording(),
                    aria_label: "Record",
                    onclick: move |_| recording.set(!recording()),
                }
            }
            Button {
                label: theme.t("Practise it"),
                tone: Tone::Green,
                full_width: true,
            }

            // ---------- Pill ----------
            h2 { class: "{section}", "Pill" }
            div { class: "flex flex-wrap gap-2",
                for (i , name) in ["Tutti", "Nomi", "Verbi", "Frasi"].into_iter().enumerate() {
                    Pill {
                        key: "{i}",
                        label: name,
                        selected: chip() == i,
                        onclick: move |_| chip.set(i),
                    }
                }
            }
            div { class: "flex flex-wrap items-center gap-2",
                Pill {
                    label: "",
                    value: "1,240",
                    icon: rsx! {
                        Coins { class: "size-3.5" }
                    },
                    tone: Tone::Gold,
                }
                Pill { label: "Voice", value: "12", tone: Tone::Coral }
                Pill { label: "Reading", value: "9", tone: Tone::Blue }
                Pill { label: "Ear", value: "15", tone: Tone::Purple }
                Pill { label: "New", count: 3, variant: PillVariant::Outline }
            }
            div { class: "flex flex-wrap items-center gap-2",
                for size in Size::ALL {
                    Pill {
                        label: format!("{size:?}"),
                        tone: Tone::Green,
                        size,
                    }
                }
            }

            // ---------- Progress ----------
            h2 { class: "{section}", "Progress" }
            Progress { value: 0.64, label: "Graduation", show_value: true }
            Progress {
                shape: ProgressShape::Segments,
                value: 6.0,
                max: 10.0,
                tone: Tone::Gold,
                label: "Mastery",
                show_value: true,
            }
            Progress {
                shape: ProgressShape::Split,
                value: 0.8,
                tone: Tone::Green,
                size: Size::Lg,
            }
            div { class: "flex items-center gap-4",
                for size in Size::ALL {
                    Progress {
                        shape: ProgressShape::Ring,
                        value: 0.78,
                        tone: Tone::Blue,
                        size,
                        show_value: true,
                    }
                }
            }

            // ---------- Card ----------
            h2 { class: "{section}", "Card" }
            Card {
                tone: Tone::Gold,
                variant: CardVariant::Tinted,
                icon: rsx! {
                    Gift { class: "size-5" }
                },
                kicker: theme.t("Surprise drop"),
                title: "Il faro di Positano · ep. 1",
                subtitle: theme.t("A new episode you can follow"),
                highlighted: true,
                on_dismiss: move |_| {},
            }
            Card {
                tone: Tone::Coral,
                variant: CardVariant::Gradient,
                icon: rsx! {
                    Zap { class: "size-5" }
                },
                kicker: theme.t("Hot today"),
                title: "Energy ×3",
                action_label: "120",
                action_icon: rsx! {
                    Coins { class: "size-4" }
                },
                on_action: move |_| {},
            }
            Card {
                tone: Tone::Green,
                variant: CardVariant::Tinted,
                kicker: theme.t("Phrase of the day"),
                title: "Non vedo l'ora!",
                action_label: theme.t("Practise it"),
                on_action: move |_| {},
            }
            Card { title: theme.t("You can now"),
                ul { class: "flex list-disc flex-col gap-1 pl-5 text-sm",
                    li { "Ordinare un caffè" }
                    li { "Chiedere dov'è il bagno" }
                }
            }

            // ---------- Tile ----------
            h2 { class: "{section}", "Tile" }
            div { class: "grid grid-cols-2 gap-3",
                Tile {
                    tone: Tone::Blue,
                    icon: rsx! {
                        BookOpen { class: "size-5" }
                    },
                    title: "Al bar",
                    meta: "Tier 3 · 7 of 11",
                    progress: 0.64,
                }
                Tile {
                    icon: rsx! {
                        BookOpen { class: "size-5" }
                    },
                    title: "La casa",
                    meta: "50 of 50",
                    state: TileState::Complete,
                }
                Tile {
                    tone: Tone::Purple,
                    icon: rsx! {
                        Film { class: "size-5" }
                    },
                    title: "Al cinema",
                    meta: "Tier 1",
                    state: TileState::Locked,
                }
                Tile {
                    tone: Tone::Coral,
                    icon: rsx! {
                        Mic { class: "size-5" }
                    },
                    title: "Pronounce",
                    state: TileState::Selected,
                    footer: rsx! {
                        Pill { label: "+ Voice", tone: Tone::Coral, size: Size::Sm }
                    },
                }
            }
            div { class: "grid grid-cols-4 gap-2",
                Tile {
                    size: Size::Sm,
                    tone: Tone::Gold,
                    icon: rsx! {
                        Zap { class: "size-5" }
                    },
                    title: "Energy",
                    count: 3,
                }
                Tile {
                    size: Size::Sm,
                    tone: Tone::Purple,
                    icon: rsx! {
                        BookOpen { class: "size-5" }
                    },
                    title: "Scroll",
                    count: 2,
                }
                Tile {
                    size: Size::Sm,
                    tone: Tone::Coral,
                    initial: "G",
                    title: "Giulia",
                    state: TileState::Selected,
                }
                Tile {
                    size: Size::Sm,
                    tone: Tone::Blue,
                    initial: "M",
                    title: "Marco",
                }
            }

            // ---------- ListRow ----------
            h2 { class: "{section}", "ListRow" }
            ListRow {
                cover: true,
                thumb_tone: Tone::Purple,
                title: "La piccola libreria",
                meta: "ch. 4 of 12",
                trailing: rsx! {
                    Pill { label: "96%", tone: Tone::Green, size: Size::Sm }
                },
            }
            ListRow {
                cover: true,
                thumb_tone: Tone::Blue,
                title: "Il gatto del porto",
                meta: "—",
                trailing: rsx! {
                    Pill { label: "78%", tone: Tone::Coral, size: Size::Sm }
                },
            }
            ListRow {
                thumb_icon: rsx! {
                    Music { class: "size-5" }
                },
                title: "Cielo di Napoli",
                meta: "3:40 · 88%",
                trailing: rsx! {
                    Button { label: theme.t("Sing"), size: Size::Sm, tone: Tone::Pink }
                },
            }
            ListRow {
                title: "",
                content: rsx! {
                    Sentence { words: example.clone(), size: Size::Sm }
                },
            }

            // ---------- MediaCard ----------
            h2 { class: "{section}", "MediaCard" }
            MediaCard {
                title: "Il faro di Positano",
                meta: "Next: ep. 3",
                meta_right: "2 of 8",
                progress: 0.25,
                playing: playing(),
                on_play: move |_| playing.set(!playing()),
                overlay: rsx! {
                    Pill {
                        label: "72%",
                        tone: Tone::Green,
                        size: Size::Sm,
                        variant: PillVariant::Solid,
                    }
                },
            }
            MediaCard {
                title: "Notti romane",
                meta: "Locked",
                tone: Tone::Purple,
                locked: true,
                size: Size::Sm,
            }

            // ---------- Sentence ----------
            h2 { class: "{section}", "Sentence" }
            Sentence {
                words: scored,
                show_legend: true,
                on_word: move |i| picked_word.set(Some(i)),
            }
            if let Some(i) = picked_word() {
                p { class: "text-xs {muted}", "tapped word {i}" }
            }
            Sentence { words: lyric, tone: Tone::Pink, size: Size::Md }

            // ---------- ChatBubble ----------
            h2 { class: "{section}", "ChatBubble" }
            ChatBubble {
                text: "Ciao! Cosa prendi?",
                avatar: "G",
                on_hear: move |_| {},
                on_slow: move |_| {},
            }
            ChatBubble { avatar: "G", pending: true }
            ChatBubble {
                side: Side::You,
                text: "Un caffè, per favore.",
                score: SpeechScore::Green,
            }
            ChatBubble {
                side: Side::You,
                text: "Un cornetto…",
                score: SpeechScore::Amber,
                tone: Tone::Gold,
            }
            ChatBubble {
                side: Side::You,
                text: "Il conto?",
                score: SpeechScore::Red,
                tone: Tone::Coral,
            }

            // ---------- ScreenHeader ----------
            h2 { class: "{section}", "ScreenHeader" }
            ScreenHeader {
                title: theme.t("Vault"),
                size: Size::Lg,
                trailing: rsx! {
                    Pill {
                        label: "",
                        value: "1,240",
                        icon: rsx! {
                            Coins { class: "size-3.5" }
                        },
                        tone: Tone::Gold,
                    }
                },
            }
            ScreenHeader {
                title: "Chat",
                kicker: theme.t("Practice"),
                size: Size::Sm,
                on_back: move |_| {},
            }

            // ---------- SearchField ----------
            h2 { class: "{section}", "SearchField" }
            SearchField { value: query(), on_input: move |q| query.set(q) }
            SearchField { value: "", loading: true, on_input: move |_| {} }
            SearchField {
                value: "window",
                error: theme.t("No lifelines left today"),
                trailing: rsx! {
                    Pill { label: "EN · 0", size: Size::Sm }
                },
                on_input: move |_| {},
            }

            // ---------- Wave ----------
            h2 { class: "{section}", "Wave" }
            Wave { bars: sample.clone(), progress: 0.5 }
            Wave {
                bars: sample,
                label: theme.t("Native"),
                compare: mine,
                compare_label: theme.t("You"),
                match_pct: 84,
                recording: recording(),
            }

            // ---------- Calender (days x hours) ----------
            h2 { class: "{section}", "Calender" }
            Card { title: theme.t("When you practise"),
                Calender { counts: hours }
            }

            // ---------- composed ----------
            h2 { class: "{section}", "Composed" }
            TermHero {
                term: "il caffè",
                ipa: "/kafˈfɛ/",
                kind_label: theme.t("Noun"),
                status_label: theme.t("Holding"),
                points: 6,
                playing: playing(),
                on_hear: move |_| playing.set(!playing()),
            }
            YourTurnBar {
                hints: vec!["vorrei".to_string(), "un cornetto".to_string(), "per favore".to_string()],
                lifelines_left: 2,
                recording: recording(),
                on_mic: move |_| recording.set(!recording()),
                on_lifeline: move |_| {},
            }
            SongHeader {
                title: "Cielo di Napoli",
                artist: "Sample artist",
                position: "1:12",
                length: "3:40",
                progress: 0.33,
                playing: playing(),
                on_toggle: move |_| playing.set(!playing()),
            }
            MediaActions {
                actions: vec![
                    MediaAction::new(
                        "add",
                        "Add",
                        || {
                            rsx! {
                                Plus { class : "size-5" }
                            }
                        },
                    ),
                    MediaAction::new(
                        "import",
                        "Import file",
                        || {
                            rsx! {
                                Upload { class : "size-5" }
                            }
                        },
                    ),
                    MediaAction::new(
                        "wishlist",
                        "Wishlist",
                        || {
                            rsx! {
                                Heart { class : "size-5" }
                            }
                        },
                    ),
                ],
                on_action: move |_| {},
            }
        }
    }
}