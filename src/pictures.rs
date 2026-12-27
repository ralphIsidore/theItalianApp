//! Term pictures: one or two emoji per term, read from `data/pictures.json`.
//! Edit that file to change a picture; a term with no entry has no picture
//! yet, and picture games skip it.

use std::collections::HashMap;
use std::sync::OnceLock;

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
