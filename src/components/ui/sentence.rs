use dioxus::prelude::*;

use super::theme::{use_theme, Size, Tone};

/// How one word looks.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum WordState {
    #[default]
    Plain,
    /// Lines before and after the current lyric.
    Muted,
    /// The term on an example card.
    Highlight,
    /// A word you don't know yet (dotted gold underline).
    New,
    /// Pronunciation scores.
    Good,
    Close,
    Miss,
    /// A blank to fill (the word is hidden but keeps its width).
    Gap,
    /// A gap once answered.
    Filled,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Word {
    pub text: String,
    pub state: WordState,
}

impl Word {
    pub fn plain(text: impl Into<String>) -> Self {
        Self { text: text.into(), state: WordState::Plain }
    }
    pub fn new(text: impl Into<String>, state: WordState) -> Self {
        Self { text: text.into(), state }
    }
}

/// Split a sentence on spaces into plain words.
pub fn words_from(sentence: &str) -> Vec<Word> {
    sentence.split_whitespace().map(Word::plain).collect()
}

/// One line of Italian where each word can look different: pronunciation
/// scores, lyric gaps, a highlighted term, new words in chat.
///
/// ```ignore
/// let mut words = words_from("Dov'è il bagno?");
/// words[2].state = WordState::Close;
/// Sentence { words, size: Size::Md, show_legend: true, on_word: move |i| play_word(i) }
/// ```
#[component]
pub fn Sentence(
    words: Vec<Word>,
    #[props(default = Tone::Gold)] tone: Tone,
    #[props(default)] size: Size,
    #[props(default)] show_legend: bool,
    on_word: Option<EventHandler<usize>>,
) -> Element {
    let theme = use_theme();
    let mut tapped = use_signal(|| None::<usize>);
    let t = theme.tone(tone);
    let good = theme.tone(Tone::Green);
    let close = theme.tone(Tone::Gold);
    let miss = theme.tone(Tone::Coral);
    let tappable = on_word.is_some();

    let text_size = match size {
        Size::Sm => "text-[15px] leading-relaxed",
        Size::Md => "text-[22px] font-bold leading-snug",
        Size::Lg => "text-[28px] font-extrabold leading-snug",
    };

    let rendered: Vec<(usize, String, String)> = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let look = match w.state {
                WordState::Plain => String::new(),
                WordState::Muted => theme.muted().to_string(),
                WordState::Highlight => format!("font-bold {}", t.fg),
                WordState::New => format!("border-b-2 border-dotted {}", close.border),
                WordState::Good => format!("border-b-[3px] {} {}", good.fg, good.border),
                WordState::Close => format!("border-b-[3px] {} {}", close.fg, close.border),
                WordState::Miss => format!("border-b-[3px] {} {}", miss.fg, miss.border),
                WordState::Gap => format!("inline-block min-w-[80px] select-none border-b-[3px] text-transparent {}", t.border),
                WordState::Filled => format!("inline-block min-w-[80px] border-b-[3px] text-center {} {}", t.fg, t.border),
            };
            let picked = if tapped() == Some(i) { t.wash } else { "" };
            let cursor = if tappable { "cursor-pointer" } else { "" };
            let class = format!("rounded px-0.5 transition-colors duration-200 {look} {picked} {cursor}");
            (i, w.text.clone(), class)
        })
        .collect();

    let legend = [
        (good.fill, theme.t("clear", "chiaro")),
        (close.fill, theme.t("close", "quasi")),
        (miss.fill, theme.t("try again", "riprova")),
    ];
    let muted = theme.muted();

    rsx! {
        div { class: "flex flex-col gap-3",
            p { class: "flex flex-wrap gap-x-2 gap-y-1 {text_size}",
                for (i , text , class) in rendered {
                    span {
                        key: "{i}",
                        class: "{class}",
                        onclick: move |_| {
                            if let Some(h) = on_word {
                                tapped.set(Some(i));
                                h.call(i);
                            }
                        },
                        "{text}"
                    }
                }
            }
            if show_legend {
                div { class: "flex gap-3.5 text-[11px] {muted}",
                    for (dot , name) in legend {
                        span { class: "flex items-center gap-1.5",
                            span { class: "size-2 rounded-full {dot}" }
                            "{name}"
                        }
                    }
                }
            }
        }
    }
}
