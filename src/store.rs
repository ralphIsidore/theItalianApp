//! store.rs — one shared database connection for the whole app.
//!
//! Call `store::init()` once in `App` (it creates and fills the database on
//! first launch). After that, any screen can read with:
//!
//!     let shelves = store::read(data::vault_shelves).unwrap_or_default();      // the screen's own data.rs
//!     let player  = store::read(shared_data::player).unwrap_or_default();      // shared reads
//!
//! Reads are quick (milliseconds). Writes go through `store::write` later,
//! once practice starts recording results.

use rusqlite::Connection;
use std::sync::{Mutex, OnceLock};

use crate::db;
use crate::state::app_data_dir;

static CONN: OnceLock<Mutex<Connection>> = OnceLock::new();

/// Open the database in the app's private folder and make sure it's ready.
/// Safe to call more than once; only the first call does anything.
pub fn init() -> Result<(), String> {
    if CONN.get().is_some() {
        return Ok(());
    }
    let dir = app_data_dir().ok_or("no app data folder on this device")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let mut conn = db::open(&dir.join("app.sqlite")).map_err(|e| format!("could not open database: {e}"))?;
    db::ensure_ready(&mut conn).map_err(|e| format!("could not load starter data: {e}"))?;
    let _ = CONN.set(Mutex::new(conn));
    Ok(())
}

/// Run a read. Returns None if the database isn't open or the query failed
/// (the error is printed, never fatal).
pub fn read<T>(f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Option<T> {
    let conn = CONN.get()?.lock().ok()?;
    match f(&conn) {
        Ok(v) => Some(v),
        Err(e) => {
            eprintln!("database read failed: {e}");
            None
        }
    }
}

/// Run a write inside a transaction: all of it lands, or none of it does.
pub fn write<T>(f: impl FnOnce(&rusqlite::Transaction) -> rusqlite::Result<T>) -> Option<T> {
    let mut conn = CONN.get()?.lock().ok()?;
    let tx = match conn.transaction() {
        Ok(tx) => tx,
        Err(e) => {
            eprintln!("database write failed: {e}");
            return None;
        }
    };
    match f(&tx).and_then(|v| tx.commit().map(|_| v)) {
        Ok(v) => Some(v),
        Err(e) => {
            eprintln!("database write failed: {e}");
            None
        }
    }
}
