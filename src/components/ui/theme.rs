//! The theme every ui component reads. Built first: it turns the user's
//! settings (dark mode, language) into ready-made Tailwind classes and text.
//!
//! Rule for every component: never write a colour class by hand. Ask the
//! theme: `theme.surface()`, `theme.tone(Tone::Gold).solid`, `theme.t("Back")`.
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

/// The colour theme bought in the Market (Notte is free and the default).
/// It changes the page, card and line colours; tones stay the same.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Palette {
    #[default]
    Notte,
    Amalfi,
    Terracotta,
    Venezia,
    Toscana,
    Sicilia,
    Lavanda,
}

impl Palette {
    /// From the Market's unlockable id ("theme-amalfi").
    pub fn from_key(key: &str) -> Self {
        match key {
            "theme-amalfi" => Palette::Amalfi,
            "theme-terracotta" => Palette::Terracotta,
            "theme-venezia" => Palette::Venezia,
            "theme-toscana" => Palette::Toscana,
            "theme-sicilia" => Palette::Sicilia,
            "theme-lavanda" => Palette::Lavanda,
            _ => Palette::Notte,
        }
    }
}

/// The aura bought in the Market: a glow round the screen that grows while
/// you practise days in a row (gentle from 3 days, brighter at 7, strongest
/// at 14). A missed day just lets it rest. Nessuna (none) is the default.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Aura {
    #[default]
    Nessuna,
    Azzurra,
    Oro,
    Viola,
}

impl Aura {
    pub fn from_key(key: &str) -> Self {
        match key {
            "aura-azzurra" => Aura::Azzurra,
            "aura-oro" => Aura::Oro,
            "aura-viola" => Aura::Viola,
            _ => Aura::Nessuna,
        }
    }
}

/// How bright the aura is for a streak: 0 off, 1 gentle, 2 brighter, 3 strongest.
pub fn aura_level(streak: u32) -> u8 {
    match streak {
        0..=2 => 0,
        3..=6 => 1,
        7..=13 => 2,
        _ => 3,
    }
}

/// The Vault shelf style bought in the Market: a frame round each shelf tile.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum ShelfStyle {
    #[default]
    Classico,
    Legno,
    Marmo,
    Veneziana,
}

impl ShelfStyle {
    pub fn from_key(key: &str) -> Self {
        match key {
            "shelf-legno" => ShelfStyle::Legno,
            "shelf-marmo" => ShelfStyle::Marmo,
            "shelf-veneziana" => ShelfStyle::Veneziana,
            _ => ShelfStyle::Classico,
        }
    }
}

/// Everything bought that changes how the app looks, plus the streak the aura reads.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Looks {
    pub palette: Palette,
    pub aura: Aura,
    pub aura_level: u8,
    pub shelf: ShelfStyle,
}

fn looks_in_use() -> Looks {
    crate::store::read(|c| {
        use crate::screens::market::data as market;
        Ok(Looks {
            palette: Palette::from_key(&market::active(c, "theme")),
            aura: Aura::from_key(&market::active(c, "aura")),
            aura_level: aura_level(market::practice_streak(c)),
            shelf: ShelfStyle::from_key(&market::active(c, "shelf_style")),
        })
    })
    .unwrap_or_default()
}

/// The looks in use, shared by every component (read from the database once).
pub static LOOKS: GlobalSignal<Looks> = Signal::global(looks_in_use);

/// Read the looks again: after choosing one in the Market or Settings, and
/// after practice (the streak may have grown).
pub fn refresh_palette() {
    let next = looks_in_use();
    if *LOOKS.peek() != next {
        *LOOKS.write() = next;
    }
}

/// What the current settings look like to a component.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Theme {
    pub dark: bool,
    pub lang: Language,
    pub palette: Palette,
    pub aura: Aura,
    pub aura_level: u8,
    pub shelf: ShelfStyle,
}

/// Call at the top of any component. Re-renders it when settings or the
/// theme in use change.
pub fn use_theme() -> Theme {
    let settings = use_settings();
    let s = settings.read();
    let looks = LOOKS();
    Theme {
        dark: s.dark_mode,
        lang: s.language,
        palette: looks.palette,
        aura: looks.aura,
        aura_level: looks.aura_level,
        shelf: looks.shelf,
    }
}

impl Theme {
    /// Interface text in the current language. Write the English; the
    /// translation comes from data/strings/<language>.json (see i18n.rs).
    pub fn t<'a>(&self, english: &'a str) -> &'a str {
        crate::i18n::tr(self.lang, english)
    }

    // Base colours. The greys match the nav and settings drawer you already have.
    /// The page background, with the aura's glow when you're on a streak.
    pub fn bg(&self) -> String {
        let colour = match (self.palette, self.dark) {
            (Palette::Notte, true) => "bg-gray-900",
            (Palette::Notte, false) => "bg-white",
            (Palette::Amalfi, true) => "bg-slate-900",
            (Palette::Amalfi, false) => "bg-sky-50",
            (Palette::Terracotta, true) => "bg-stone-900",
            (Palette::Terracotta, false) => "bg-orange-50",
            (Palette::Venezia, true) => "bg-teal-950",
            (Palette::Venezia, false) => "bg-teal-50",
            (Palette::Toscana, true) => "bg-green-950",
            (Palette::Toscana, false) => "bg-lime-50",
            (Palette::Sicilia, true) => "bg-amber-950",
            (Palette::Sicilia, false) => "bg-yellow-50",
            (Palette::Lavanda, true) => "bg-violet-950",
            (Palette::Lavanda, false) => "bg-violet-50",
        };
        format!("{colour} {}", self.aura_glow())
    }
    /// The aura's glow round the screen: none, or brighter with the streak.
    pub fn aura_glow(&self) -> &'static str {
        match (self.aura, self.aura_level) {
            (Aura::Nessuna, _) | (_, 0) => "",
            (Aura::Azzurra, 1) => "transition-shadow duration-1000 shadow-[inset_0_0_60px_rgba(56,189,248,0.25)]",
            (Aura::Azzurra, 2) => "transition-shadow duration-1000 shadow-[inset_0_0_90px_rgba(56,189,248,0.4)]",
            (Aura::Azzurra, _) => "transition-shadow duration-1000 shadow-[inset_0_0_130px_rgba(56,189,248,0.55)]",
            (Aura::Oro, 1) => "transition-shadow duration-1000 shadow-[inset_0_0_60px_rgba(251,191,36,0.25)]",
            (Aura::Oro, 2) => "transition-shadow duration-1000 shadow-[inset_0_0_90px_rgba(251,191,36,0.4)]",
            (Aura::Oro, _) => "transition-shadow duration-1000 shadow-[inset_0_0_130px_rgba(251,191,36,0.55)]",
            (Aura::Viola, 1) => "transition-shadow duration-1000 shadow-[inset_0_0_60px_rgba(168,85,247,0.25)]",
            (Aura::Viola, 2) => "transition-shadow duration-1000 shadow-[inset_0_0_90px_rgba(168,85,247,0.4)]",
            (Aura::Viola, _) => "transition-shadow duration-1000 shadow-[inset_0_0_130px_rgba(168,85,247,0.55)]",
        }
    }
    /// The frame round each Vault shelf tile, from the shelf style in use.
    pub fn shelf_frame(&self) -> &'static str {
        match self.shelf {
            ShelfStyle::Classico => "",
            ShelfStyle::Legno => "rounded-3xl p-1.5 bg-gradient-to-b from-amber-600 via-amber-800 to-amber-950 shadow-md",
            ShelfStyle::Marmo => "rounded-3xl p-1.5 bg-gradient-to-br from-stone-100 via-gray-300 to-stone-200 shadow-md",
            ShelfStyle::Veneziana => "rounded-3xl p-1.5 bg-gradient-to-br from-yellow-400 via-red-800 to-yellow-600 shadow-lg",
        }
    }
    pub fn surface(&self) -> &'static str {
        match (self.palette, self.dark) {
            (Palette::Notte, true) => "bg-gray-800",
            (Palette::Notte, false) => "bg-gray-50",
            (Palette::Amalfi, true) => "bg-slate-800",
            (Palette::Amalfi, false) => "bg-white",
            (Palette::Terracotta, true) => "bg-stone-800",
            (Palette::Terracotta, false) => "bg-white",
            (Palette::Venezia, true) => "bg-teal-900",
            (Palette::Venezia, false) => "bg-white",
            (Palette::Toscana, true) => "bg-green-900",
            (Palette::Toscana, false) => "bg-white",
            (Palette::Sicilia, true) => "bg-amber-900",
            (Palette::Sicilia, false) => "bg-white",
            (Palette::Lavanda, true) => "bg-violet-900",
            (Palette::Lavanda, false) => "bg-white",
        }
    }
    pub fn deep(&self) -> &'static str {
        match (self.palette, self.dark) {
            (Palette::Notte, true) => "bg-gray-950",
            (Palette::Notte, false) => "bg-gray-100",
            (Palette::Amalfi, true) => "bg-slate-950",
            (Palette::Amalfi, false) => "bg-sky-100",
            (Palette::Terracotta, true) => "bg-stone-950",
            (Palette::Terracotta, false) => "bg-orange-100",
            (Palette::Venezia, true) => "bg-slate-950",
            (Palette::Venezia, false) => "bg-teal-100",
            (Palette::Toscana, true) => "bg-stone-950",
            (Palette::Toscana, false) => "bg-lime-100",
            (Palette::Sicilia, true) => "bg-stone-950",
            (Palette::Sicilia, false) => "bg-yellow-100",
            (Palette::Lavanda, true) => "bg-slate-950",
            (Palette::Lavanda, false) => "bg-violet-100",
        }
    }
    pub fn line(&self) -> &'static str {
        match (self.palette, self.dark) {
            (Palette::Notte, true) => "border-gray-700",
            (Palette::Notte, false) => "border-gray-200",
            (Palette::Amalfi, true) => "border-slate-700",
            (Palette::Amalfi, false) => "border-sky-200",
            (Palette::Terracotta, true) => "border-stone-700",
            (Palette::Terracotta, false) => "border-orange-200",
            (Palette::Venezia, true) => "border-teal-800",
            (Palette::Venezia, false) => "border-teal-200",
            (Palette::Toscana, true) => "border-green-800",
            (Palette::Toscana, false) => "border-lime-200",
            (Palette::Sicilia, true) => "border-amber-800",
            (Palette::Sicilia, false) => "border-yellow-200",
            (Palette::Lavanda, true) => "border-violet-800",
            (Palette::Lavanda, false) => "border-violet-200",
        }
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