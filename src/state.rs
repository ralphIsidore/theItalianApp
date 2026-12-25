use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Folder name used for the settings file. Rename to your app's name.
pub const APP_DIR: &str = "my-app";

/// Android only: must match `identifier` under `[bundle]` in Dioxus.toml.
pub const ANDROID_PACKAGE: &str = "com.example.TheItalianApp";

// ---------- language ----------

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Language {
    English,
    Italian,
}

// ---------- models ----------

/// The three jobs that need an AI model.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum ModelKind {
    Transcription, // video / song -> text (Whisper)
    Pronunciation, // phoneme recognizer for scoring speech
    Stories,       // small language model for short stories
}

impl ModelKind {
    pub const ALL: [ModelKind; 3] = [
        ModelKind::Transcription,
        ModelKind::Pronunciation,
        ModelKind::Stories,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ModelKind::Transcription => "Transcription",
            ModelKind::Pronunciation => "Pronunciation",
            ModelKind::Stories => "Stories",
        }
    }

    /// Model choices shown in Settings: (id, label).
    /// Placeholders for now; the ids get mapped to real model files later.
    pub fn options(self) -> &'static [(&'static str, &'static str)] {
        match self {
            ModelKind::Transcription => &[
                ("whisper-base", "Base · ~60 MB"),
                ("whisper-small", "Small · ~200 MB"),
            ],
            ModelKind::Pronunciation => &[
                ("phoneme-small", "Small · ~100 MB"),
                ("phoneme-large", "Large · ~300 MB"),
            ],
            ModelKind::Stories => &[
                ("llm-1b", "1B · ~0.8 GB"),
                ("llm-3b", "3B · ~2 GB"),
            ],
        }
    }
}

/// Settings for one model. Changing any field reloads that model.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ModelSettings {
    pub enabled: bool,
    pub model_id: String,
    /// CPU threads for inference. 2 is a safe default on phones.
    pub threads: usize,
}

impl ModelSettings {
    fn new(model_id: &str) -> Self {
        Self { enabled: true, model_id: model_id.to_string(), threads: 2 }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ModelsConfig {
    pub transcription: ModelSettings,
    pub pronunciation: ModelSettings,
    pub stories: ModelSettings,
}

impl Default for ModelsConfig {
    fn default() -> Self {
        Self {
            transcription: ModelSettings::new("whisper-base"),
            pronunciation: ModelSettings::new("phoneme-small"),
            stories: ModelSettings::new("llm-1b"),
        }
    }
}

impl ModelsConfig {
    pub fn get(&self, kind: ModelKind) -> &ModelSettings {
        match kind {
            ModelKind::Transcription => &self.transcription,
            ModelKind::Pronunciation => &self.pronunciation,
            ModelKind::Stories => &self.stories,
        }
    }

    pub fn get_mut(&mut self, kind: ModelKind) -> &mut ModelSettings {
        match kind {
            ModelKind::Transcription => &mut self.transcription,
            ModelKind::Pronunciation => &mut self.pronunciation,
            ModelKind::Stories => &mut self.stories,
        }
    }
}

// ---------- app settings ----------

/// `#[serde(default)]` lets an older settings file load even after new
/// fields are added; missing fields take their default value.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub dark_mode: bool,
    pub language: Language,
    pub models: ModelsConfig,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            dark_mode: false,
            language: Language::English,
            models: ModelsConfig::default(),
        }
    }
}

impl AppSettings {
    /// Read settings from disk, or use defaults if there's no file yet.
    pub fn load() -> Self {
        settings_path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    /// Write settings to disk. Failures are logged, never fatal.
    pub fn save(&self) {
        let Some(path) = settings_path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&path, json) {
                    eprintln!("could not save settings: {e}");
                }
            }
            Err(e) => eprintln!("could not serialize settings: {e}"),
        }
    }
}

fn settings_path() -> Option<PathBuf> {
    app_data_dir().map(|dir| dir.join("settings.json"))
}

/// Folder where the app keeps its own files (settings, downloaded models).
///
/// Desktop / iOS: the system's app-data folder + APP_DIR.
#[cfg(not(target_os = "android"))]
pub fn app_data_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|dir| dir.join(APP_DIR))
}

/// Android: the app's private folder. Only this app can read it, and it
/// always can (no permission prompts, no shared-storage rules). Copy files
/// in from your computer with `adb shell run-as <package> cp ...`.
/// Android deletes it when the app is uninstalled.
#[cfg(target_os = "android")]
pub fn app_data_dir() -> Option<PathBuf> {
    Some(PathBuf::from(format!("/data/data/{ANDROID_PACKAGE}/files")))
}

// ---------- media library ----------

/// One file the user added from the file system.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MediaItem {
    /// File name exactly as picked (e.g. "Il-Piccolo-Principe.epub").
    pub file: String,
    /// Display name: file name without its extension.
    pub name: String,
    /// File size in bytes as reported by the picker.
    pub size: u64,
}

/// The three kinds of media the user can add.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaKind {
    Book,
    Song,
    Video,
}

impl MediaKind {
    /// Extensions the file picker offers for this kind.
    pub fn accept(self) -> &'static str {
        match self {
            MediaKind::Book => ".epub,.pdf,.txt,.mobi,.azw3,.fb2,.djvu,.cbz,.cbr",
            MediaKind::Song => ".mp3,.m4a,.wav,.ogg,.flac,.aac,.opus",
            MediaKind::Video => ".mp4,.mkv,.mov,.webm,.avi",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaLibrary {
    pub books: Vec<MediaItem>,
    pub songs: Vec<MediaItem>,
    pub videos: Vec<MediaItem>,
}

impl Default for MediaLibrary {
    fn default() -> Self {
        Self {
            books: vec![],
            songs: vec![],
            videos: vec![],
        }
    }
}

impl MediaLibrary {
    /// Load the library from disk, or empty if no file exists yet.
    pub fn load() -> Self {
        library_path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    /// Save the library to disk. Failures are logged, never fatal.
    pub fn save(&self) {
        let Some(path) = library_path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&path, json) {
                    eprintln!("could not save media library: {e}");
                }
            }
            Err(e) => eprintln!("could not serialize media library: {e}"),
        }
    }

    /// The items of the given kind.
    pub fn items(&self, kind: MediaKind) -> &[MediaItem] {
        match kind {
            MediaKind::Book => &self.books,
            MediaKind::Song => &self.songs,
            MediaKind::Video => &self.videos,
        }
    }

    /// Add one picked file to the library of the given kind.
    /// A file already in the list is not added twice.
    pub fn add(&mut self, kind: MediaKind, file: &str, size: u64) {
        let list = match kind {
            MediaKind::Book => &mut self.books,
            MediaKind::Song => &mut self.songs,
            MediaKind::Video => &mut self.videos,
        };
        // the file picker can fire `change` twice for one selection
        if list.iter().any(|item| item.file == file) {
            return;
        }
        // display name = file name without extension
        let name = file
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .filter(|stem| !stem.is_empty())
            .unwrap_or(file);
        list.push(MediaItem {
            file: file.to_string(),
            name: name.to_string(),
            size,
        });
    }
}

fn library_path() -> Option<PathBuf> {
    app_data_dir().map(|dir| dir.join("media_library.json"))
}

// ---------- hooks ----------

/// Call once, in `App`. Loads saved settings and saves them on every change.
pub fn use_app_state() -> Signal<AppSettings> {
    let settings = use_context_provider(|| Signal::new(AppSettings::load()));
    use_effect(move || settings.read().save());
    settings
}

/// Call once, in `MediaScreen`. Loads the saved media library, provides it
/// to the media pages below, and saves it on every change.
pub fn provide_media_library() -> Signal<MediaLibrary> {
    let library = use_context_provider(|| Signal::new(MediaLibrary::load()));
    use_effect(move || library.read().save());
    library
}

/// Call anywhere below `MediaScreen` to read or change the library.
pub fn use_media_library() -> Signal<MediaLibrary> {
    use_context::<Signal<MediaLibrary>>()
}

/// Read-only access to the settings (call after `use_app_state`).
pub fn use_settings() -> Signal<AppSettings> {
    use_context::<Signal<AppSettings>>()
}