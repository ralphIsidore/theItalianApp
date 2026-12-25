// One folder per screen: the screen file, plus data.rs for what it reads.
// The folders are `pub` so app_data.rs can reach each screen's data.rs.
pub mod key;      pub use key::KeyScreen; 
pub mod vault;    pub use vault::VaultScreen;
pub mod media;    pub use media::MediaScreen;
pub mod practice; pub use practice::PracticeScreen;
pub mod market;   pub use market::MarketScreen;
