//! The loot box reveal: what you won pops up over the screen in Italian,
//! flips to English for a moment (so you know what "Modi di dire" means
//! without looking it up), flips back to Italian, then drops away toward
//! its place on the page.
//!
//! Call `show_reward(&reward)` wherever a box is opened (Market, end of a
//! round). `LootReveal` is mounted once in App and plays it over any screen.

use dioxus::prelude::*;
use icons::{Coins, Gift};

use crate::components::*;
use crate::screens::market::data::BoxReward;

/// What the reveal shows: the Italian name, its English meaning (none for
/// names that are the same in English), and a small label of what kind it is.
#[derive(Clone, PartialEq, Debug)]
pub struct Reveal {
    pub italian: String,
    pub english: Option<String>,
    /// English, for `theme.t`: "Secret pack", "New theme", "Coins" …
    pub kind: &'static str,
    pub coins: bool,
}

/// The reveal playing now, if any.
pub static REVEAL: GlobalSignal<Option<Reveal>> = Signal::global(|| None);

/// Each step's length, in milliseconds: pop in (Italian), English, Italian
/// again, then drop away.
const STEPS_MS: [u64; 4] = [900, 1300, 700, 500];

/// The English meaning of an Italian name from the Market or a secret pack.
pub fn english_for(italian: &str) -> Option<&'static str> {
    Some(match italian {
        "Narratore" => "Narrator",
        "Nonna" => "Grandma",
        "Giovane" => "Young",
        "Notte" => "Night",
        "Venezia" => "Venice",
        "Toscana" => "Tuscany",
        "Sicilia" => "Sicily",
        "Lavanda" => "Lavender",
        "Terracotta" => "Terracotta (baked clay)",
        "Nessuna" => "None",
        "Aura azzurra" => "Sky-blue aura",
        "Aura d'oro" => "Golden aura",
        "Aura viola" => "Purple aura",
        "Classico" => "Classic",
        "Legno" => "Wood",
        "Marmo" => "Marble",
        "Libreria veneziana" => "Venetian bookcase",
        "Colloquio di lavoro" => "Job interview",
        "In viaggio" => "Travelling",
        "Al ristorante" => "At the restaurant",
        "Capitolo bonus" => "Bonus chapter",
        "Al bar" => "At the café",
        "In città" => "In the city",
        "Dal dottore" => "At the doctor's",
        "Al mercato" => "At the market",
        "Modi di dire" => "Sayings (idioms)",
        "In cucina con la nonna" => "In the kitchen with Grandma",
        "Proverbi" => "Proverbs",
        "Allo stadio" => "At the stadium",
        _ => return None,
    })
}

/// What a box gave, as a reveal.
pub fn reveal_for(reward: &BoxReward) -> Reveal {
    match reward {
        BoxReward::Coins { amount, multiplier } => Reveal {
            italian: if *multiplier > 1 { format!("{amount} monete! ×{multiplier}") } else { format!("{amount} monete") },
            english: Some(format!("{amount} coins")),
            kind: "Coins",
            coins: true,
        },
        BoxReward::Pack { name, .. } => Reveal {
            italian: name.clone(),
            english: english_for(name).map(String::from),
            kind: "Secret pack",
            coins: false,
        },
        BoxReward::Unlock { name, category, .. } => Reveal {
            italian: name.clone(),
            english: english_for(name).map(String::from),
            kind: match category.as_str() {
                "phrase_pack" => "Phrase pack",
                "theme" => "New colours",
                "aura" => "New aura",
                "shelf_style" => "New shelves",
                "voice" => "New voice",
                _ => "Surprise",
            },
            coins: false,
        },
    }
}

/// Play the reveal for what a box just gave.
pub fn show_reward(reward: &BoxReward) {
    crate::sfx::play(crate::sfx::Cue::Reveal);
    *REVEAL.write() = Some(reveal_for(reward));
}

/// Mounted once in App: plays `REVEAL` over whatever screen is open.
#[component]
pub fn LootReveal() -> Element {
    let theme = use_theme();
    // 0 pop in (Italian) · 1 English · 2 Italian again · 3 drop away
    let mut step = use_signal(|| 0usize);
    let mut playing = use_signal(|| None::<Reveal>);

    // a new reveal: start it, and step through on a timer thread
    use_effect(move || {
        let Some(next) = REVEAL() else { return };
        playing.set(Some(next));
        step.set(0);
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<usize>();
        std::thread::spawn(move || {
            for (i, ms) in STEPS_MS.iter().enumerate() {
                std::thread::sleep(std::time::Duration::from_millis(*ms));
                if tx.unbounded_send(i + 1).is_err() {
                    break;
                }
            }
        });
        spawn(async move {
            use futures_util::StreamExt;
            while let Some(s) = rx.next().await {
                if s >= STEPS_MS.len() {
                    playing.set(None);
                    *REVEAL.write() = None;
                } else {
                    step.set(s);
                }
            }
        });
    });

    let Some(r) = playing() else { return rsx! {} };
    // names that are the same in English skip the English step
    let show_english = step() == 1 && r.english.is_some();
    let text = if show_english { r.english.clone().unwrap_or_default() } else { r.italian.clone() };
    let small = if show_english { theme.t("in English").to_string() } else { theme.t(r.kind).to_string() };
    // pop in, flip (a quick squeeze on the English step), then shrink and drop toward the page
    let motion = match step() {
        0 => "scale-100 opacity-100 translate-y-0",
        1 => "scale-105 opacity-100 translate-y-0",
        2 => "scale-100 opacity-100 translate-y-0",
        _ => "scale-50 opacity-0 translate-y-40",
    };
    let gold = theme.tone(Tone::Gold);
    let card = format!(
        "pointer-events-auto mx-6 rounded-3xl border-2 shadow-2xl px-6 py-5 flex flex-col items-center gap-2 text-center transition-all duration-500 ease-out {} {} {} {motion}",
        theme.surface(),
        gold.border,
        theme.text()
    );
    let word_class = if show_english {
        format!("text-2xl font-extrabold italic {}", theme.muted())
    } else {
        format!("text-3xl font-extrabold {}", gold.fg)
    };
    let icon = if r.coins { rsx! { Coins { class: "size-10" } } } else { rsx! { Gift { class: "size-10" } } };

    rsx! {
        div {
            class: "fixed inset-x-0 top-24 z-[70] flex justify-center pointer-events-none",
            onclick: move |_| {
                playing.set(None);
                *REVEAL.write() = None;
            },
            div { class: card,
                span { class: format!("animate-bounce {}", gold.fg), {icon} }
                span { class: format!("text-xs uppercase tracking-wide {}", theme.muted()), "{small}" }
                span { key: "{step}", class: word_class, "{text}" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_italian_name_has_its_meaning() {
        assert_eq!(english_for("Modi di dire"), Some("Sayings (idioms)"));
        let r = reveal_for(&BoxReward::Pack { id: "secret-nonna".into(), name: "In cucina con la nonna".into() });
        assert_eq!(r.english.as_deref(), Some("In the kitchen with Grandma"));
        // a name that's the same in English has none, and skips that step
        assert_eq!(reveal_for(&BoxReward::Unlock { key: "theme-amalfi".into(), name: "Amalfi".into(), category: "theme".into() }).english, None);
    }
}
