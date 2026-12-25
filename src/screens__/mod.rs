// One folder per screen: mod.rs is the screen, data.rs is what it reads.
mod key;      pub use key::KeyScreen;
mod vault;    pub use vault::VaultScreen;
mod media;    pub use media::MediaScreen;
mod practice; pub use practice::PracticeScreen;
mod market;   pub use market::MarketScreen;
