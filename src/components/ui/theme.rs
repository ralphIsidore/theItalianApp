//! The theme every ui component reads. Built first: it turns the user's
//! settings (dark mode, language) into ready-made Tailwind classes and text.
//!
//! Rule for every component: never write a colour class by hand. Ask the
//! theme: `theme.surface()`, `theme.tone(Tone::Gold).solid`, `theme.t("Back", "Indietro")`.
//! Every class below is written out in full so Tailwind can find it.

use dioxus::prelude::*;

use crate::state::{use_settings, Language};

// ---------- tone and size ----------

/// A colour role. Components take a `tone` prop instead of a colour.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Tone {
    #[default]
    Neutral,
    Gold,
    Green,
    Coral,
    Blue,
    Purple,
    Pink,
}

impl Tone {
    pub const ALL: [Tone; 7] = [
        Tone::Neutral,
        Tone::Gold,
        Tone::Green,
        Tone::Coral,
        Tone::Blue,
        Tone::Purple,
        Tone::Pink,
    ];
}

/// Small / medium / large. Each component decides what that means for it.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Size {
    Sm,
    #[default]
    Md,
    Lg,
}

impl Size {
    pub const ALL: [Size; 3] = [Size::Sm, Size::Md, Size::Lg];
}

/// The classes for one tone in the current theme.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ToneClasses {
    /// Strong background with readable text on it (buttons, selected chips).
    pub solid: &'static str,
    /// Light background with tone-coloured text (badges, icon squares).
    pub soft: &'static str,
    /// Very light background only, no text colour (tinted cards, bubbles).
    pub wash: &'static str,
    /// Tone-coloured text.
    pub fg: &'static str,
    /// Tone-coloured border.
    pub border: &'static str,
    /// Tone-coloured background for bars and dots.
    pub fill: &'static str,
    /// A soft ring, for "active" and "highlighted".
    pub ring: &'static str,
    /// The tone as "r,g,b", for inline gradients.
    pub rgb: &'static str,
}

// ---------- theme ----------

/// What the current settings look like to a component.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Theme {
    pub dark: bool,
    pub lang: Language,
}

/// Call at the top of any component. Re-renders it when settings change.
pub fn use_theme() -> Theme {
    let settings = use_settings();
    let s = settings.read();
    Theme { dark: s.dark_mode, lang: s.language }
}

impl Theme {
    /// Pick the English or Italian text for the current interface language.
    pub fn t<'a>(&self, en: &'a str, it: &'a str) -> &'a str {
        match self.lang {
            Language::English => en,
            Language::Italian => it,
        }
    }

    // Base colours. The greys match the nav and settings drawer you already have.
    pub fn bg(&self) -> &'static str {
        if self.dark { "bg-gray-900" } else { "bg-white" }
    }
    pub fn surface(&self) -> &'static str {
        if self.dark { "bg-gray-800" } else { "bg-gray-50" }
    }
    pub fn deep(&self) -> &'static str {
        if self.dark { "bg-gray-950" } else { "bg-gray-100" }
    }
    pub fn line(&self) -> &'static str {
        if self.dark { "border-gray-700" } else { "border-gray-200" }
    }
    pub fn text(&self) -> &'static str {
        if self.dark { "text-white" } else { "text-gray-900" }
    }
    pub fn muted(&self) -> &'static str {
        if self.dark { "text-gray-400" } else { "text-gray-500" }
    }
    pub fn subtle(&self) -> &'static str {
        if self.dark { "text-gray-300" } else { "text-gray-700" }
    }
    /// Empty part of a bar, empty calendar day.
    pub fn track(&self) -> &'static str {
        if self.dark { "bg-gray-700" } else { "bg-gray-200" }
    }
    /// Track colour as text, for svg strokes that use currentColor.
    pub fn track_text(&self) -> &'static str {
        if self.dark { "text-gray-700" } else { "text-gray-200" }
    }
    /// Small counters and badges that sit on top of things.
    pub fn counter(&self) -> &'static str {
        if self.dark { "bg-white text-gray-900" } else { "bg-gray-900 text-white" }
    }

    /// All classes for one tone.
    pub fn tone(&self, tone: Tone) -> ToneClasses {
        let d = self.dark;
        match tone {
            Tone::Neutral => ToneClasses {
                solid: if d { "bg-white text-gray-900" } else { "bg-gray-900 text-white" },
                soft: if d { "bg-gray-700 text-gray-200" } else { "bg-gray-100 text-gray-700" },
                wash: if d { "bg-gray-800" } else { "bg-gray-50" },
                fg: if d { "text-gray-300" } else { "text-gray-600" },
                border: if d { "border-gray-600" } else { "border-gray-300" },
                fill: if d { "bg-gray-400" } else { "bg-gray-500" },
                ring: if d { "ring-gray-600" } else { "ring-gray-200" },
                rgb: "156,163,175",
            },
            Tone::Gold => ToneClasses {
                solid: "bg-amber-400 text-amber-950",
                soft: if d { "bg-amber-400/15 text-amber-300" } else { "bg-amber-100 text-amber-800" },
                wash: if d { "bg-amber-400/10" } else { "bg-amber-50" },
                fg: if d { "text-amber-300" } else { "text-amber-700" },
                border: if d { "border-amber-400" } else { "border-amber-500" },
                fill: "bg-amber-400",
                ring: if d { "ring-amber-400/30" } else { "ring-amber-200" },
                rgb: "245,196,81",
            },
            Tone::Green => ToneClasses {
                solid: if d { "bg-emerald-400 text-emerald-950" } else { "bg-emerald-600 text-white" },
                soft: if d { "bg-emerald-400/15 text-emerald-300" } else { "bg-emerald-100 text-emerald-800" },
                wash: if d { "bg-emerald-400/10" } else { "bg-emerald-50" },
                fg: if d { "text-emerald-400" } else { "text-emerald-700" },
                border: if d { "border-emerald-400" } else { "border-emerald-600" },
                fill: if d { "bg-emerald-400" } else { "bg-emerald-500" },
                ring: if d { "ring-emerald-400/30" } else { "ring-emerald-200" },
                rgb: "52,211,153",
            },
            Tone::Coral => ToneClasses {
                solid: if d { "bg-red-400 text-red-950" } else { "bg-red-500 text-white" },
                soft: if d { "bg-red-400/15 text-red-300" } else { "bg-red-100 text-red-700" },
                wash: if d { "bg-red-400/10" } else { "bg-red-50" },
                fg: if d { "text-red-400" } else { "text-red-600" },
                border: if d { "border-red-400" } else { "border-red-500" },
                fill: if d { "bg-red-400" } else { "bg-red-500" },
                ring: if d { "ring-red-400/30" } else { "ring-red-200" },
                rgb: "255,122,102",
            },
            Tone::Blue => ToneClasses {
                solid: if d { "bg-sky-300 text-sky-950" } else { "bg-sky-600 text-white" },
                soft: if d { "bg-sky-400/15 text-sky-300" } else { "bg-sky-100 text-sky-800" },
                wash: if d { "bg-sky-400/10" } else { "bg-sky-50" },
                fg: if d { "text-sky-300" } else { "text-sky-700" },
                border: if d { "border-sky-300" } else { "border-sky-600" },
                fill: if d { "bg-sky-300" } else { "bg-sky-500" },
                ring: if d { "ring-sky-400/30" } else { "ring-sky-200" },
                rgb: "127,184,255",
            },
            Tone::Purple => ToneClasses {
                solid: if d { "bg-violet-300 text-violet-950" } else { "bg-violet-600 text-white" },
                soft: if d { "bg-violet-400/15 text-violet-300" } else { "bg-violet-100 text-violet-800" },
                wash: if d { "bg-violet-400/10" } else { "bg-violet-50" },
                fg: if d { "text-violet-300" } else { "text-violet-700" },
                border: if d { "border-violet-300" } else { "border-violet-600" },
                fill: if d { "bg-violet-300" } else { "bg-violet-500" },
                ring: if d { "ring-violet-400/30" } else { "ring-violet-200" },
                rgb: "201,167,255",
            },
            Tone::Pink => ToneClasses {
                solid: if d { "bg-pink-300 text-pink-950" } else { "bg-pink-600 text-white" },
                soft: if d { "bg-pink-400/15 text-pink-300" } else { "bg-pink-100 text-pink-800" },
                wash: if d { "bg-pink-400/10" } else { "bg-pink-50" },
                fg: if d { "text-pink-300" } else { "text-pink-700" },
                border: if d { "border-pink-300" } else { "border-pink-600" },
                fill: if d { "bg-pink-300" } else { "bg-pink-500" },
                ring: if d { "ring-pink-400/30" } else { "ring-pink-200" },
                rgb: "255,143,184",
            },
        }
    }

    /// Inline style for a soft gradient in a tone (Card gradient, MediaCard fallback).
    pub fn gradient_style(&self, tone: Tone) -> String {
        let rgb = self.tone(tone).rgb;
        let strength = if self.dark { "0.28" } else { "0.22" };
        format!("background-image: linear-gradient(135deg, rgba({rgb},{strength}), rgba({rgb},0) 75%)")
    }
}
