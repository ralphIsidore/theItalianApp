//! app_data.rs — what's in the database, held as signals the whole app can read.
//!
//! Two kinds of state, two files:
//!   state.rs     your settings (dark mode, language, models). Saved to settings.json on the device.
//!   app_data.rs  your learning data (terms, shelves, coins, days). Read from app.sqlite.
//!
//! Where every field comes from:
//!
//!   field          read by                                     shown on
//!   ------------   -----------------------------------------   ----------------------------
//!   player         shared_data::player                         Home, Market, coin pills
//!   stats          shared_data::stats                          Home
//!   counts         shared_data::counts                         Home, Vault
//!   graduation     screens::key::data::graduation              Home
//!   can_do         screens::key::data::can_do (in the          Home
//!                  interface language from state.rs)
//!   phrase_of_day  screens::key::data::phrase_of_day           Home
//!   days           screens::key::data::practice_days           Home calendar (days you showed up)
//!   hours          screens::key::data::practice_hours          Home: when you practise (days x hours)
//!   shelves        screens::vault::data::vault_shelves         Vault
//!   characters     screens::practice::data::chat_characters    Practice > Chat
//!   inventory      screens::market::data::inventory            Market
//!   books          pages::media::data::books                   Media > Books
//!   songs          pages::media::data::songs                   Media > Music
//!   videos         pages::media::data::videos                  Media > Video
//!
//! Lists that depend on a choice on screen (one shelf's terms, a term's page,
//! search results) aren't kept here: the screen reads them when it needs them,
//! with store::read(data::shelf_terms ...) and friends.
//!
//! Use:
//!   in App, after store::init():   use_app_data_provider();
//!   in any screen:                 let data = use_app_data();
//!                                  let coins = data.player.read().coins;
//!   after something changes:       data.refresh_after_practice();

use dioxus::prelude::*;

use crate::pages as media_data; // pages re-exports media::data's items
use crate::screens::key::data as key_data;
use crate::screens::market::data as market_data;
use crate::screens::practice::data as practice_data;
use crate::screens::vault::data as vault_data;
use crate::shared_data::{self, Counts, Player, Stat, TermSummary};
use crate::state::{use_settings, AppSettings};
use crate::store;

/// Weeks shown on the Home calendar.
pub const CALENDAR_WEEKS: u32 = 12;

#[derive(Clone, Copy)]
pub struct AppData {
    // shared by several screens
    pub player: Signal<Player>,
    pub stats: Signal<Vec<Stat>>,
    pub counts: Signal<Counts>,
    // Key (Home)
    pub graduation: Signal<key_data::Graduation>,
    pub can_do: Signal<Vec<key_data::CanDo>>,
    pub phrase_of_day: Signal<Option<TermSummary>>,
    pub days: Signal<key_data::PracticeDays>,
    pub hours: Signal<key_data::HourActivity>,
    // Vault
    pub shelves: Signal<Vec<vault_data::Shelf>>,
    // Practice
    pub characters: Signal<Vec<practice_data::ChatCharacter>>,
    // Market
    pub inventory: Signal<Vec<market_data::InventoryItem>>,
    // Media pages
    pub books: Signal<Vec<media_data::BookItem>>,
    pub songs: Signal<Vec<media_data::SongItem>>,
    pub videos: Signal<Vec<media_data::VideoItem>>,
    // the settings signal from state.rs (for the interface language)
    settings: Signal<AppSettings>,
}

/// Call once in `App`, after `store::init()`. Reads everything once, and
/// re-reads the "You can now" lines whenever the interface language changes.
pub fn use_app_data_provider() -> AppData {
    let settings = use_settings();
    let data = use_context_provider(|| AppData::load(settings));

    // on the bus (events.rs): when a round ends, the lists every screen
    // shows (XP, words, books' readiness…) are read again
    crate::events::use_events(move |e| {
        if let crate::events::AppEvent::RoundFinished { .. } = e {
            data.refresh_after_practice();
        }
    });

    use_effect(move || {
        let lang = settings.read().language; // re-runs when the language changes
        let mut can_do = data.can_do;
        can_do.set(store::read(|c| key_data::can_do(c, lang)).unwrap_or_default());
    });

    data
}

/// Call in any screen or page below `App`.
pub fn use_app_data() -> AppData {
    use_context::<AppData>()
}

/// Read one thing, or its empty value if the database isn't ready.
fn get<T: Default>(f: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T>) -> T {
    store::read(f).unwrap_or_default()
}

impl AppData {
    fn load(settings: Signal<AppSettings>) -> Self {
        let lang = settings.read().language;
        AppData {
            player: Signal::new(get(shared_data::player)),
            stats: Signal::new(get(shared_data::stats)),
            counts: Signal::new(get(shared_data::counts)),
            graduation: Signal::new(get(key_data::graduation)),
            can_do: Signal::new(get(|c| key_data::can_do(c, lang))),
            phrase_of_day: Signal::new(get(key_data::phrase_of_day)),
            days: Signal::new(get(|c| key_data::practice_days(c, CALENDAR_WEEKS))),
            hours: Signal::new(get(|c| key_data::practice_hours(c, CALENDAR_WEEKS))),
            shelves: Signal::new(get(vault_data::vault_shelves)),
            characters: Signal::new(get(practice_data::chat_characters)),
            inventory: Signal::new(get(market_data::inventory)),
            books: Signal::new(get(media_data::books)),
            songs: Signal::new(get(media_data::songs)),
            videos: Signal::new(get(media_data::videos)),
            settings,
        }
    }

    /// Everything, e.g. after importing a backup.
    pub fn refresh_all(self) {
        self.refresh_after_practice();
        self.refresh_after_market();
        self.refresh_after_media();
        let mut characters = self.characters;
        characters.set(get(practice_data::chat_characters));
    }

    /// After a practice round: progress, XP, coins from drops, shelves, Home.
    pub fn refresh_after_practice(self) {
        let lang = self.settings.read().language;
        let AppData { mut player, mut stats, mut counts, mut graduation, mut can_do, mut phrase_of_day, mut days, mut hours, mut shelves, .. } = self;
        player.set(get(shared_data::player));
        stats.set(get(shared_data::stats));
        counts.set(get(shared_data::counts));
        graduation.set(get(key_data::graduation));
        can_do.set(get(|c| key_data::can_do(c, lang)));
        phrase_of_day.set(get(key_data::phrase_of_day));
        days.set(get(|c| key_data::practice_days(c, CALENDAR_WEEKS)));
        hours.set(get(|c| key_data::practice_hours(c, CALENDAR_WEEKS)));
        shelves.set(get(vault_data::vault_shelves));
        // a book's readiness % moves as its words do: show the new number now
        self.refresh_after_media();
    }

    /// After buying, selling or opening a loot box: coins and the bag.
    pub fn refresh_after_market(self) {
        let AppData { mut player, mut inventory, .. } = self;
        player.set(get(shared_data::player));
        inventory.set(get(market_data::inventory));
    }

    /// After adding, importing or finishing media.
    pub fn refresh_after_media(self) {
        let AppData { mut books, mut songs, mut videos, .. } = self;
        books.set(get(media_data::books));
        songs.set(get(media_data::songs));
        videos.set(get(media_data::videos));
    }
}
