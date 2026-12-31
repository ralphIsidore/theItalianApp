//! Reusable ui pieces. All of them read colours and language from `theme`,
//! which reads your settings. Data and per-use state come in as props.

mod glyphs; pub use glyphs::*; // icons the components draw themselves (private)

mod theme; pub use theme::*;

mod button; pub use button::*;
mod pill; pub use pill::*;
mod progress; pub use progress::*;
mod card; pub use card::*;
mod tile; pub use tile::*;
mod list_row; pub use list_row::*;
mod media_card; pub use media_card::*;
mod sentence; pub use sentence::*;
mod chat_bubble; pub use chat_bubble::*;
mod screen_header; pub use screen_header::*;
mod search_field; pub use search_field::*;
mod wave; pub use wave::*;
mod calendar; pub use calendar::*;

mod composed; pub use composed::*;
mod gallery; pub use gallery::*;
