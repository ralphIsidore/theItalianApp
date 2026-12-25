//! i18n.rs — interface text. Code is written in English; translations live in files.
//!
//!   data/strings/it.json   "Vault": "Cassaforte", "Practice": "Pratica", ...
//!   data/strings/en.json   only needed for keyed lines such as "canDo.coffee"
//!
//! In components:  `theme.t("Vault")`   (Theme reads the language from settings)
//! Anywhere else:  `i18n::tr(lang, "Vault")`
//!
//! Adding a language later = one more file and one more match arm below.
//! A line with no translation yet shows in English, so nothing ever breaks.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::state::Language;

const EN: &str = include_str!("./data/strings/en.json");
const IT: &str = include_str!("./data/strings/it.json");

fn table(cell: &'static OnceLock<HashMap<String, String>>, raw: &str) -> &'static HashMap<String, String> {
    cell.get_or_init(|| {
        let parsed: HashMap<String, serde_json::Value> = serde_json::from_str(raw).unwrap_or_default();
        parsed
            .into_iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string())))
            .collect()
    })
}

fn english() -> &'static HashMap<String, String> {
    static CELL: OnceLock<HashMap<String, String>> = OnceLock::new();
    table(&CELL, EN)
}

fn italian() -> &'static HashMap<String, String> {
    static CELL: OnceLock<HashMap<String, String>> = OnceLock::new();
    table(&CELL, IT)
}

/// The text for `source` in `lang`.
/// `source` is either the English text itself ("Vault") or a key ("canDo.coffee").
pub fn tr<'a>(lang: Language, source: &'a str) -> &'a str {
    let found = match lang {
        Language::English => english().get(source),
        // Italian falls back to the English line for keys that only exist in en.json
        Language::Italian => italian().get(source).or_else(|| english().get(source)),
    };
    match found {
        Some(text) => text.as_str(),
        None => source,
    }
}
