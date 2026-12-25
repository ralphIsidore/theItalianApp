use dioxus::prelude::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Language {
    English,
    Italian,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AppSettings {
    pub dark_mode: bool,
    pub language: Language,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self { dark_mode: false, language: Language::English }
    }
}

pub fn use_app_state() -> Signal<AppSettings> {
    use_context_provider(|| Signal::new(AppSettings::default()))
}

pub fn use_settings() -> Signal<AppSettings> {
    use_context::<Signal<AppSettings>>()
}