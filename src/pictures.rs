//! Term pictures. Two kinds:
//! - drawings: 3D clay pictures made by `tools/make_pictures.py`, saved as
//!   `assets/pictures/<term id>.webp` and listed in `data/picture-index.json`
//!   (the script writes that list; rebuild the app to pick up new ones);
//! - emoji, from `data/pictures.json`, used for any term without a drawing.
//! A term with neither has no picture yet, and picture games skip it.
//!
//! Show a term's picture with `pictures::view(id, emoji_class, img_class)`.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use dioxus::prelude::*;

const INDEX_JSON: &str = include_str!("./data/picture-index.json");
/// The drawings folder, bundled with the app.
const DRAWINGS: Asset = asset!("../assets/pictures");

fn drawn() -> &'static HashSet<String> {
    static SET: OnceLock<HashSet<String>> = OnceLock::new();
    SET.get_or_init(|| serde_json::from_str::<Vec<String>>(INDEX_JSON).unwrap_or_default().into_iter().collect())
}

/// Does this term have a drawing?
pub fn has_drawing(term_id: &str) -> bool {
    drawn().contains(term_id)
}

/// The address of a term's drawing, if it has one.
pub fn drawing_src(term_id: &str) -> Option<String> {
    has_drawing(term_id).then(|| format!("{DRAWINGS}/{term_id}.webp"))
}

/// A term's picture: its drawing if there is one, else its emoji, else nothing.
/// `emoji_class` sizes the emoji (e.g. "text-4xl"), `img_class` the drawing (e.g. "size-20").
pub fn view(term_id: &str, emoji_class: &str, img_class: &str) -> Element {
    if let Some(src) = drawing_src(term_id) {
        let class = format!("{img_class} object-contain rounded-2xl");
        return rsx! {
            img {
                class,
                src,
                alt: "",
                draggable: "false",
            }
        };
    }
    match picture(term_id) {
        Some(emoji) => {
            let class = format!("{emoji_class} leading-none");
            rsx! {
                span { class, "{emoji}" }
            }
        }
        None => rsx! {},
    }
}

/// Does this term have any picture (a drawing or an emoji)?
pub fn has_any(term_id: &str) -> bool {
    has_drawing(term_id) || picture(term_id).is_some()
}

const PICTURES_JSON: &str = include_str!("./data/pictures.json");

fn pictures() -> &'static HashMap<String, String> {
    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    MAP.get_or_init(|| {
        let json: serde_json::Value = serde_json::from_str(PICTURES_JSON).unwrap_or_default();
        json["pictures"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(id, v)| v.as_str().filter(|s| !s.is_empty()).map(|s| (id.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default()
    })
}

/// The picture for a term, if it has one.
pub fn picture(term_id: &str) -> Option<&'static str> {
    pictures().get(term_id).map(String::as_str)
}

/// How many terms have a picture.
pub fn count() -> usize {
    pictures().len()
}
