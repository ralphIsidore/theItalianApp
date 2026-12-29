//! Keeping your progress: backups, restoring them, safe upgrades, starting over.
//!
//! * Updating the app keeps everything. The database lives in the app's own
//!   folder, which Android keeps when you install a new build over the old
//!   one. Only uninstalling the app (or "Clear storage") deletes it.
//! * Upgrades are additive: tables, columns and indexes that a newer build
//!   adds are created in your existing database on start (`upgrade`). Nothing
//!   is ever deleted or reloaded on start.
//! * Backups: one file (a full copy of the database) in the phone's
//!   Download/ItalianApp folder, outside the app, so it survives uninstalling.
//!   "Save a backup" any time, plus one automatic backup a day (the last 5
//!   are kept).
//! * Restore: pick a backup from that folder, or choose a backup file from
//!   anywhere on the phone. Your current progress is saved as a backup first.
//! * Start over: saves a backup, then begins again with a fresh database.
//!
//! Lyrics, subtitles and pictures you made stay in the app's folder; the
//! backup holds your progress, Vault, coins, looks and library list.

use std::path::{Path, PathBuf};

use dioxus::prelude::*;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};

use crate::components::*;

const SCHEMA: &str = include_str!("./data/schema.sql");
const AUTO_KEEP: usize = 5;

// ---------- where things are ----------

/// The live database.
pub fn database_path() -> Option<PathBuf> {
    crate::state::app_data_dir().map(|d| d.join("app.sqlite"))
}

/// Download/ItalianApp: outside the app, so it survives uninstalling.
pub fn backup_dir() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    {
        Some(PathBuf::from("/storage/emulated/0/Download/ItalianApp"))
    }
    #[cfg(not(target_os = "android"))]
    {
        crate::state::app_data_dir().map(|d| d.join("backups"))
    }
}

/// A backup file on the phone.
#[derive(Clone, PartialEq, Debug)]
pub struct BackupFile {
    pub path: PathBuf,
    pub name: String,
    /// made automatically (once a day)
    pub auto: bool,
    pub bytes: u64,
    /// seconds since 1970, for sorting
    pub modified: u64,
}

impl BackupFile {
    /// "2026-12-28 14:05" from the file name, or the name itself.
    pub fn when(&self) -> String {
        let stem = self.name.trim_end_matches(".db");
        let date = stem.rsplit_once("backup-").map(|(_, d)| d).unwrap_or(stem);
        match date.len() {
            15 => format!("{} {}:{}", &date[..10], &date[11..13], &date[13..15]), // 2026-12-28-1405
            _ => date.to_string(),
        }
    }
}

/// Backups in Download/ItalianApp, newest first.
pub fn list_backups() -> Vec<BackupFile> {
    let Some(dir) = backup_dir() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out: Vec<BackupFile> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = path.file_name()?.to_string_lossy().to_string();
            if !(name.starts_with("italian-app-") && name.ends_with(".db")) {
                return None;
            }
            let meta = e.metadata().ok()?;
            let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            Some(BackupFile { auto: name.contains("-auto-"), bytes: meta.len(), modified, name, path })
        })
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then(b.name.cmp(&a.name)));
    out
}

fn stamp(conn: &Connection, fmt: &str) -> String {
    conn.query_row("SELECT strftime(?1, 'now', 'localtime')", params![fmt], |r| r.get(0)).unwrap_or_else(|_| "backup".into())
}

// ---------- saving ----------

/// Copy the database into Download/ItalianApp. `auto`: the daily one.
pub fn save_backup(auto: bool) -> Result<PathBuf, String> {
    let dir = backup_dir().ok_or("no folder for backups")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    crate::store::read(|c| {
        let name = if auto {
            format!("italian-app-auto-backup-{}.db", stamp(c, "%Y-%m-%d"))
        } else {
            format!("italian-app-backup-{}.db", stamp(c, "%Y-%m-%d-%H%M"))
        };
        let path = dir.join(name);
        let _ = std::fs::remove_file(&path); // VACUUM INTO won't overwrite
        // a clean, complete copy, even while the app is using the database
        c.execute("VACUUM INTO ?1", params![path.display().to_string()])?;
        Ok(path)
    })
    .ok_or_else(|| "couldn't copy the database".to_string())
}

/// Once a day, on start: an automatic backup; only the newest 5 are kept.
/// Runs on its own thread so start-up isn't slowed down.
pub fn daily_backup() {
    std::thread::spawn(|| {
        let today = crate::store::read(|c| Ok(stamp(c, "%Y-%m-%d"))).unwrap_or_default();
        let last: Option<String> = crate::store::read(|c| {
            c.query_row("SELECT value FROM meta WHERE key = 'last_auto_backup'", [], |r| r.get(0)).optional()
        })
        .flatten();
        if today.is_empty() || last.as_deref() == Some(today.as_str()) {
            return;
        }
        if save_backup(true).is_ok() {
            crate::store::write(|tx| {
                tx.execute(
                    "INSERT INTO meta (key, value) VALUES ('last_auto_backup', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![today],
                )
            });
            for old in list_backups().into_iter().filter(|b| b.auto).skip(AUTO_KEEP) {
                let _ = std::fs::remove_file(old.path);
            }
        }
    });
}

// ---------- checking and restoring ----------

/// What a backup holds, shown before restoring it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct BackupSummary {
    pub words_known: i64,
    pub coins: i64,
}

/// Is this file a backup of this app? What's in it?
pub fn check_backup(path: &Path) -> Result<BackupSummary, String> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| "that file can't be opened".to_string())?;
    let kit: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'starter_kit_id'", [], |r| r.get(0))
        .optional()
        .map_err(|_| "that isn't a backup of this app".to_string())?;
    if kit.is_none() {
        return Err("that isn't a backup of this app".into());
    }
    let words_known = conn
        .query_row("SELECT COUNT(*) FROM term_progress WHERE status IN ('familiar', 'mastered')", [], |r| r.get(0))
        .unwrap_or(0);
    let coins = conn.query_row("SELECT COALESCE(SUM(coins_delta), 0) FROM ledger", [], |r| r.get(0)).unwrap_or(0);
    Ok(BackupSummary { words_known, coins })
}

/// Replace your progress with a backup's. Your current progress is saved as
/// a backup first, so nothing is lost.
pub fn restore(path: &Path) -> Result<(), String> {
    check_backup(path)?;
    // copy it in first: the backup may be in a folder the app can't keep open
    let tmp = crate::state::app_data_dir().ok_or("no app folder")?.join("restore.tmp");
    std::fs::copy(path, &tmp).map_err(|e| format!("couldn't read the backup: {e}"))?;
    let _ = save_backup(false);
    let result = crate::store::replace_with(&tmp);
    let _ = std::fs::remove_file(&tmp);
    result
}

/// Restore from a file's bytes (a backup chosen with the phone's file picker).
pub fn restore_bytes(bytes: &[u8]) -> Result<(), String> {
    let tmp = crate::state::app_data_dir().ok_or("no app folder")?.join("chosen.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    let result = restore(&tmp);
    let _ = std::fs::remove_file(&tmp);
    result
}

/// Save a backup, then begin again with a fresh database.
pub fn start_over() -> Result<(), String> {
    save_backup(false)?;
    crate::store::start_fresh()
}

// ---------- upgrades: add what's new, never remove ----------

/// Bring an existing database up to this build's schema: create tables,
/// indexes and triggers it doesn't have yet, and add missing columns. Never
/// drops or rewrites anything. Changes it can't make safely are skipped.
pub fn upgrade(conn: &Connection) {
    let Ok(wanted) = Connection::open_in_memory() else { return };
    let schema: String = SCHEMA.lines().filter(|l| !l.trim_start().starts_with("PRAGMA")).collect::<Vec<_>>().join("\n");
    if wanted.execute_batch(&schema).is_err() {
        return;
    }
    let objects = |c: &Connection| -> Vec<(String, String, Option<String>)> {
        c.prepare("SELECT type, name, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'")
            .and_then(|mut q| q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
            .unwrap_or_default()
    };
    let have: std::collections::HashSet<(String, String)> = objects(conn).into_iter().map(|(t, n, _)| (t, n)).collect();
    let want = objects(&wanted);

    // tables first, then what hangs off them
    for kind in ["table", "index", "trigger", "view"] {
        for (t, name, sql) in want.iter().filter(|(t, _, _)| t == kind) {
            if have.contains(&(t.clone(), name.clone())) {
                if t == "table" {
                    add_missing_columns(conn, &wanted, name);
                }
                continue;
            }
            if let Some(sql) = sql {
                if let Err(e) = conn.execute_batch(sql) {
                    eprintln!("upgrade: couldn't add {kind} {name}: {e}");
                }
            }
        }
    }
}

/// (name, type, not null, default)
fn columns(conn: &Connection, table: &str) -> Vec<(String, String, bool, Option<String>)> {
    conn.prepare(&format!("PRAGMA table_info(\"{}\")", table.replace('"', "")))
        .and_then(|mut q| q.query_map([], |r| Ok((r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0, r.get(4)?)))?.collect())
        .unwrap_or_default()
}

fn add_missing_columns(conn: &Connection, wanted: &Connection, table: &str) {
    let have: Vec<String> = columns(conn, table).into_iter().map(|c| c.0).collect();
    for (name, kind, not_null, default) in columns(wanted, table) {
        if have.contains(&name) {
            continue;
        }
        // SQLite can only add NOT NULL columns that have a default
        let mut sql = format!("ALTER TABLE \"{table}\" ADD COLUMN \"{name}\" {kind}");
        if let Some(d) = &default {
            sql.push_str(&format!(" DEFAULT {d}"));
            if not_null {
                sql.push_str(" NOT NULL");
            }
        }
        if let Err(e) = conn.execute_batch(&sql) {
            eprintln!("upgrade: couldn't add {table}.{name}: {e}");
        }
    }
}

// ---------- Settings: Your data ----------

#[derive(Clone, PartialEq)]
enum Asking {
    Nothing,
    Restore(BackupFile, BackupSummary),
    StartOver,
}

/// The "Your data" part of Settings: save a backup, restore one, start over.
#[component]
pub fn DataSection(border: &'static str, chip: &'static str) -> Element {
    let theme = use_theme();
    let data = crate::app_data::use_app_data();
    let mut backups = use_signal(list_backups);
    let mut note = use_signal(|| None::<(bool, String)>);
    let mut asking = use_signal(|| Asking::Nothing);

    let save = move |_: MouseEvent| {
        match save_backup(false) {
            Ok(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                note.set(Some((true, theme.t("Saved {f} in Download/ItalianApp.").replace("{f}", &name))));
            }
            Err(e) => note.set(Some((false, theme.t("Couldn't save the backup: {e}").replace("{e}", &e)))),
        }
        backups.set(list_backups());
    };

    let mut finish_restore = move |result: Result<(), String>| {
        match result {
            Ok(()) => {
                data.refresh_after_media();
                data.refresh_after_practice();
                crate::components::refresh_palette();
                note.set(Some((true, theme.t("Restored. Welcome back!").to_string())));
            }
            Err(e) => note.set(Some((false, theme.t("Couldn't restore: {e}").replace("{e}", &e)))),
        }
        asking.set(Asking::Nothing);
        backups.set(list_backups());
    };

    // a backup chosen with the phone's file picker
    let chosen = move |e: FormEvent| {
        let files = e.files();
        spawn(async move {
            let Some(file) = files.into_iter().next() else { return };
            match file.read_bytes().await {
                Ok(bytes) => finish_restore(restore_bytes(&bytes)),
                Err(_) => note.set(Some((false, theme.t("Couldn't read that file.").to_string()))),
            }
        });
    };

    let list = backups();
    let n_backups = list.len();
    let last_line = list
        .first()
        .map(|b| theme.t("Latest backup: {d}").replace("{d}", &b.when()))
        .unwrap_or_else(|| theme.t("No backups yet.").to_string());
    let note_view = note().map(|(ok, text)| (if ok { "text-green-500" } else { "text-red-400" }, text));

    rsx! {
        div { class: "space-y-3 pt-4 border-t {border}",
            h3 { class: "text-base font-semibold", {theme.t("Your data")} }
            p { class: "text-xs opacity-70",
                {
                    theme
                        .t(
                            "Updating the app keeps your progress. Only uninstalling it deletes it, so the app also saves a backup in Download/ItalianApp once a day (the last 5 are kept). After reinstalling, restore one here.",
                        )
                }
            }
            p { class: "text-xs opacity-70", "{last_line}" }
            if let Some((color, text)) = note_view {
                p { class: "text-sm {color}", "{text}" }
            }
            button {
                class: "w-full px-3 py-2 rounded bg-green-600 text-white text-sm font-semibold",
                onclick: save,
                {theme.t("Save a backup now")}
            }

            match asking() {
                Asking::Restore(file, summary) => {
                    let question = theme
                        .t(
                            "Restore the backup from {d}? It has {w} words you know and {c} coins. Your progress now is saved as a backup first.",
                        )
                        .replace("{d}", &file.when())
                        .replace("{w}", &summary.words_known.to_string())
                        .replace("{c}", &summary.coins.to_string());
                    let path = file.path.clone();
                    rsx! {
                        div { class: "space-y-2 rounded border p-3 {border}",
                            p { class: "text-sm", "{question}" }
                            div { class: "flex gap-2",
                                button {
                                    class: "flex-1 px-3 py-2 rounded bg-blue-600 text-white text-sm font-semibold",
                                    onclick: move |_| finish_restore(restore(&path)),
                                    {theme.t("Restore")}
                                }
                                button {
                                    class: "flex-1 px-3 py-2 rounded text-sm {chip}",
                                    onclick: move |_| asking.set(Asking::Nothing),
                                    {theme.t("Cancel")}
                                }
                            }
                        }
                    }
                }
                Asking::StartOver => rsx! {
                    div { class: "space-y-2 rounded border border-red-500/60 p-3",
                        p { class: "text-sm",
                            {
                                theme
                                    .t(
                                        "Start over from the beginning? Your progress is saved as a backup first, so you can come back to it.",
                                    )
                            }
                        }
                        div { class: "flex gap-2",
                            button {
                                class: "flex-1 px-3 py-2 rounded bg-red-600 text-white text-sm font-semibold",
                                onclick: move |_| {
                                    match start_over() {
                                        Ok(()) => {
                                            data.refresh_after_media();
                                            data.refresh_after_practice();
                                            crate::components::refresh_palette();
                                            note.set(
                                                Some((
                                                    true,
                                                    theme
                                                        .t(
                                                            "A fresh start. Your old progress is in Download/ItalianApp.",
                                                        )
                                                        .to_string(),
                                                )),
                                            );
                                        }
                                        Err(e) => {
                                            note.set(
                                                Some((false, theme.t("Couldn't start over: {e}").replace("{e}", &e))),
                                            )
                                        }
                                    }
                                    asking.set(Asking::Nothing);
                                    backups.set(list_backups());
                                },
                                {theme.t("Start over")}
                            }
                            button {
                                class: "flex-1 px-3 py-2 rounded text-sm {chip}",
                                onclick: move |_| asking.set(Asking::Nothing),
                                {theme.t("Cancel")}
                            }
                        }
                    }
                },
                Asking::Nothing => rsx! {},
            }

            if n_backups > 0 {
                span { class: "text-sm font-medium", {theme.t("Restore a backup")} }
                div { class: "space-y-1",
                    for file in list.into_iter().take(8) {
                        BackupRow {
                            key: "{file.name}",
                            chip,
                            file: file.clone(),
                            on_pick: move |f: BackupFile| {
                                match check_backup(&f.path) {
                                    Ok(summary) => asking.set(Asking::Restore(f, summary)),
                                    Err(e) => note.set(Some((false, e))),
                                }
                            },
                        }
                    }
                }
            }
            // after reinstalling, Android may hide the old backups from the
            // app: choosing the file yourself always works
            label { class: "block w-full px-3 py-2 rounded text-sm text-center cursor-pointer {chip}",
                {theme.t("Choose a backup file…")}
                input { r#type: "file", class: "hidden", onchange: chosen }
            }
            button {
                class: "w-full px-3 py-2 rounded text-sm text-red-400 border border-red-500/40",
                onclick: move |_| asking.set(Asking::StartOver),
                {theme.t("Start over…")}
            }
        }
    }
}

#[component]
fn BackupRow(file: BackupFile, chip: &'static str, on_pick: EventHandler<BackupFile>) -> Element {
    let theme = use_theme();
    let when = file.when();
    let kind = if file.auto { theme.t("automatic") } else { theme.t("saved by you") };
    let size = format!("{:.1} MB", file.bytes as f64 / 1_048_576.0);
    rsx! {
        button {
            class: "w-full flex items-center justify-between gap-2 px-3 py-2 rounded text-sm text-left {chip}",
            onclick: move |_| on_pick.call(file.clone()),
            span { class: "flex flex-col",
                span { class: "font-medium", "{when}" }
                span { class: "text-xs opacity-70", "{kind} · {size}" }
            }
            span { class: "text-xs font-semibold", {theme.t("Restore")} }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_names_read_as_dates() {
        let b = |name: &str| BackupFile { path: name.into(), name: name.into(), auto: name.contains("-auto-"), bytes: 0, modified: 0 };
        assert_eq!(b("italian-app-backup-2026-12-28-1405.db").when(), "2026-12-28 14:05");
        assert_eq!(b("italian-app-auto-backup-2026-12-28.db").when(), "2026-12-28");
        assert!(b("italian-app-auto-backup-2026-12-28.db").auto);
    }
}
