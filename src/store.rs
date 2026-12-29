//! store.rs — one shared database connection for the whole app.
//!
//! Call `store::init()` once in `App` (it creates and fills the database on
//! first launch). After that, any screen can read with:
//!
//!     let shelves = store::read(data::vault_shelves).unwrap_or_default();      // the screen's own data.rs
//!     let player  = store::read(shared_data::player).unwrap_or_default();      // shared reads
//!
//! Your data is never wiped on start: updates only add what's new
//! (backup::upgrade). Backups and restoring live in backup.rs.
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
    // a newer build may add tables or columns: add them, keep everything else
    crate::backup::upgrade(&conn);
    let _ = CONN.set(Mutex::new(conn));
    // one automatic backup a day, outside the app (survives uninstalling)
    crate::backup::daily_backup();
    Ok(())
}

/// Swap the live database for another file (a backup being restored).
/// The file is checked by backup::restore before this is called.
pub fn replace_with(file: &std::path::Path) -> Result<(), String> {
    let dir = app_data_dir().ok_or("no app data folder on this device")?;
    let live = dir.join("app.sqlite");
    let cell = CONN.get().ok_or("the database isn't open")?;
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    // finish pending writes, then let go of the file
    let _ = guard.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    *guard = Connection::open_in_memory().map_err(|e| e.to_string())?;
    let swap = || -> Result<Connection, String> {
        for side in ["app.sqlite-wal", "app.sqlite-shm"] {
            let _ = std::fs::remove_file(dir.join(side));
        }
        std::fs::copy(file, &live).map_err(|e| format!("could not copy the backup in: {e}"))?;
        let mut conn = db::open(&live).map_err(|e| format!("could not open the restored database: {e}"))?;
        db::ensure_ready(&mut conn).map_err(|e| format!("the restored database isn't ready: {e}"))?;
        crate::backup::upgrade(&conn);
        Ok(conn)
    };
    match swap() {
        Ok(conn) => {
            *guard = conn;
            Ok(())
        }
        Err(e) => {
            // whatever happened, keep the app working on what's there
            if let Ok(conn) = db::open(&live) {
                *guard = conn;
            }
            Err(e)
        }
    }
}

/// Begin again with a fresh database (Settings → Start over, after a backup).
pub fn start_fresh() -> Result<(), String> {
    let dir = app_data_dir().ok_or("no app data folder on this device")?;
    let live = dir.join("app.sqlite");
    let cell = CONN.get().ok_or("the database isn't open")?;
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Connection::open_in_memory().map_err(|e| e.to_string())?;
    for name in ["app.sqlite", "app.sqlite-wal", "app.sqlite-shm"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    let mut conn = db::open(&live).map_err(|e| format!("could not open database: {e}"))?;
    db::ensure_ready(&mut conn).map_err(|e| format!("could not load starter data: {e}"))?;
    *guard = conn;
    Ok(())
}

/// Run a read. Returns None if the database isn't open or the query failed
/// (the error is printed, never fatal).
pub fn read<T>(f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Option<T> {
    // a panic elsewhere must not lock the database for good
    let conn = CONN.get()?.lock().unwrap_or_else(|e| e.into_inner());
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
    let mut conn = CONN.get()?.lock().unwrap_or_else(|e| e.into_inner());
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
