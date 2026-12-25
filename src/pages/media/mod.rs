mod data; pub use data::*; 
mod book; pub use book::*; 
mod music; pub use music::*; 
mod video; pub use video::*; 

/// Rotating tile colours for user-added media.
pub const TILE_COLORS: [&str; 4] = ["#f0836a", "#6f5fae", "#417f99", "#71904f"];

/// Human-readable file size: "1.2 MB".
pub fn fmt_size(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1_000_000_000.0)
    } else if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{:.1} KB", bytes as f64 / 1_000.0)
    } else {
        format!("{bytes} B")
    }
}
