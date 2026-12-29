//! What a new story added to your Vault.
//!
//! When a story is saved, its words you haven't learned yet become "up next":
//! a short list at the top of the Vault, newest first, that shrinks as each
//! word turns familiar. A toast says so the moment the story is ready, and the
//! "story ready" card on Books names the new words too.
//!
//! The list stays small on purpose: at most 10 words at a time, and at most
//! 10 new ones a day. Everything else waits out of sight and moves in as you
//! learn, so the Vault never piles up.
//!
//! Kept in the meta table: `vault_up_next` (the shown list), `vault_waiting`
//! (the queue), `vault_promoted` (today's count) and `vault_last_story`.

use dioxus::prelude::*;
use rusqlite::{params, Connection, OptionalExtension, Result, Transaction};

use crate::components::*;
use crate::models::{use_story_writer, StoryJob};
use crate::store;

/// Most words on the "Up next" list at once, so it always looks finishable.
const SHOWN_MAX: usize = 10;
/// Most new words that join the list in one day.
const DAILY_NEW: usize = 10;
/// Most words waiting behind the list (oldest dropped after that).
const WAITING_MAX: usize = 300;
/// How long the toast stays up.
const TOAST_SECONDS: u64 = 6;

/// What one story added.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct StoryNews {
    /// words in the story you haven't learned yet (their text)
    pub new_words: Vec<String>,
    /// whole sentences, which Speaking can now use
    pub sentences: u32,
}

fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| r.get(0)).optional()
}

fn meta_set(tx: &Transaction, key: &str, value: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn ids_from(json: Option<String>) -> Vec<String> {
    json.and_then(|j| serde_json::from_str::<Vec<String>>(&j).ok()).unwrap_or_default()
}

/// Call right after a generated story is registered (same transaction): puts
/// its not-yet-learned words at the front of "up next" and remembers what the
/// story added, for the toast and the Books card.
pub fn record_story(tx: &Transaction, book_id: &str, body: &str) -> Result<StoryNews> {
    // the story's words that are still locked, in the order of their counts
    let fresh: Vec<(String, String)> = tx
        .prepare(
            "SELECT t.id, t.text FROM media_terms m
             JOIN terms t ON t.id = m.term_id
             LEFT JOIN term_progress p ON p.term_id = t.id
             WHERE m.media_type = 'book' AND m.media_id = ?1
               AND t.type IN ('word', 'phrase', 'idiom')
               AND COALESCE(p.status, 'locked') = 'locked'
             ORDER BY m.occurrences DESC, COALESCE(t.frequency_rank, 999999)",
        )?
        .query_map(params![book_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;

    add_up_next(tx, &fresh.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>())?;

    let news = StoryNews {
        new_words: fresh.into_iter().map(|(_, text)| text).collect(),
        sentences: body.split_inclusive(['.', '!', '?']).filter(|s| s.split_whitespace().count() >= 3).count() as u32,
    };
    let saved = serde_json::json!({ "book": book_id, "words": news.new_words, "sentences": news.sentences });
    meta_set(tx, "vault_last_story", &serde_json::to_string(&saved).unwrap_or_default())?;
    Ok(news)
}

/// New words from a story or song: they wait out of sight, and join the
/// visible "Up next" list a few at a time (see `promote`). No repeats.
pub fn add_up_next(tx: &Transaction, ids: &[String]) -> Result<()> {
    let shown = ids_from(meta_get(tx, "vault_up_next")?);
    let mut waiting = ids_from(meta_get(tx, "vault_waiting")?);
    for id in ids {
        if !waiting.contains(id) && !shown.contains(id) {
            waiting.push(id.clone());
        }
    }
    let extra = waiting.len().saturating_sub(WAITING_MAX);
    waiting.drain(..extra);
    meta_set(tx, "vault_waiting", &serde_json::to_string(&waiting).unwrap_or_else(|_| "[]".into()))?;
    promote(tx).map(|_| ())
}

/// Take words back out of "Up next" and the waiting list (a removed song's
/// words). Words you've started learning aren't in either list, so they stay.
pub fn forget_up_next(tx: &Transaction, ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    for key in ["vault_up_next", "vault_waiting"] {
        let kept: Vec<String> = ids_from(meta_get(tx, key)?).into_iter().filter(|id| !ids.contains(id)).collect();
        meta_set(tx, key, &serde_json::to_string(&kept).unwrap_or_else(|_| "[]".into()))?;
    }
    // the freed room fills from the queue as usual
    promote(tx).map(|_| ())
}

fn is_locked(conn: &Connection, id: &str) -> Result<bool> {
    let status: Option<String> =
        conn.query_row("SELECT status FROM term_progress WHERE term_id = ?1", params![id], |r| r.get(0)).optional()?;
    Ok(status.as_deref().unwrap_or("locked") == "locked")
}

/// Keep "Up next" small: learned words leave it, and waiting words move in
/// while it has room (at most `SHOWN_MAX`) and today's allowance lasts (at
/// most `DAILY_NEW` a day). Returns how many are still waiting.
pub fn promote(tx: &Transaction) -> Result<usize> {
    let today: String = tx.query_row("SELECT date('now', 'localtime')", [], |r| r.get(0))?;
    let mut shown: Vec<String> = Vec::new();
    for id in ids_from(meta_get(tx, "vault_up_next")?) {
        if is_locked(tx, &id)? {
            shown.push(id);
        }
    }
    let mut waiting = ids_from(meta_get(tx, "vault_waiting")?);
    // an older, longer list: the extras go back to the front of the queue
    if shown.len() > SHOWN_MAX {
        let extra: Vec<String> = shown.split_off(SHOWN_MAX);
        waiting.splice(0..0, extra);
    }
    let promoted_today = match meta_get(tx, "vault_promoted")? {
        Some(v) if v.starts_with(&today) => v.split('|').nth(1).and_then(|n| n.parse().ok()).unwrap_or(0usize),
        _ => 0,
    };
    let mut added = 0;
    while shown.len() < SHOWN_MAX && promoted_today + added < DAILY_NEW && !waiting.is_empty() {
        let id = waiting.remove(0);
        if is_locked(tx, &id)? && !shown.contains(&id) {
            shown.push(id);
            added += 1;
        }
    }
    meta_set(tx, "vault_up_next", &serde_json::to_string(&shown).unwrap_or_else(|_| "[]".into()))?;
    meta_set(tx, "vault_waiting", &serde_json::to_string(&waiting).unwrap_or_else(|_| "[]".into()))?;
    meta_set(tx, "vault_promoted", &format!("{today}|{}", promoted_today + added))?;
    Ok(waiting.len())
}

/// What the latest story added, if it was `book_id`.
pub fn story_news(conn: &Connection, book_id: &str) -> Option<StoryNews> {
    let json = meta_get(conn, "vault_last_story").ok()??;
    let v: serde_json::Value = serde_json::from_str(&json).ok()?;
    if v["book"].as_str() != Some(book_id) {
        return None;
    }
    Some(StoryNews {
        new_words: v["words"].as_array()?.iter().filter_map(|w| w.as_str().map(String::from)).collect(),
        sentences: v["sentences"].as_u64().unwrap_or(0) as u32,
    })
}

/// "Up next" for the Vault: (term id, text), words not learned yet only.
pub fn up_next(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for id in ids_from(meta_get(conn, "vault_up_next")?) {
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT t.text, COALESCE(p.status, 'locked') FROM terms t
                 LEFT JOIN term_progress p ON p.term_id = t.id WHERE t.id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((text, status)) = row {
            if status == "locked" {
                out.push((id, text));
            }
        }
    }
    Ok(out)
}

/// One line for the toast and the Books card: "3 new words added to your
/// Vault: casa, mare, sole". English for `theme.t` plus the word list.
pub fn news_line(theme: &Theme, news: &StoryNews) -> String {
    let shown: Vec<&str> = news.new_words.iter().take(4).map(String::as_str).collect();
    let more = news.new_words.len().saturating_sub(shown.len());
    let mut words = shown.join(", ");
    if more > 0 {
        words.push_str(&format!(" +{more}"));
    }
    match news.new_words.len() {
        0 => theme.t("Added to your Vault: {s} sentences to practise in Speaking.").replace("{s}", &news.sentences.to_string()),
        1 => theme.t("1 new word added to your Vault: {w}").replace("{w}", &words),
        n => theme.t("{n} new words added to your Vault: {w}").replace("{n}", &n.to_string()).replace("{w}", &words),
    }
}

// ---------- the toast ----------

/// Mounted once in App: when a story finishes (on any screen), a small toast
/// says what it added to the Vault, then goes away by itself.
#[component]
pub fn VaultToast() -> Element {
    let theme = use_theme();
    let writer = use_story_writer();
    let job = writer.job;
    let mut toast = use_signal(|| None::<String>);
    let mut shown_for = use_signal(|| None::<String>);

    use_effect(move || {
        if let StoryJob::Done(id) = job() {
            if shown_for.peek().as_deref() == Some(id.as_str()) {
                return;
            }
            shown_for.set(Some(id.clone()));
            if let Some(news) = store::read(|c| Ok(story_news(c, &id))).flatten() {
                toast.set(Some(news_line(&theme, &news)));
                spawn(async move {
                    // a plain timer thread: no async runtime timer needed
                    let (tx, mut rx) = futures_channel::mpsc::unbounded::<()>();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(TOAST_SECONDS));
                        let _ = tx.unbounded_send(());
                    });
                    use futures_util::StreamExt;
                    let _ = rx.next().await;
                    toast.set(None);
                });
            }
        }
    });

    rsx! {
        if let Some(line) = toast() {
            div {
                class: format!(
                    "fixed left-3 right-3 top-4 z-40 rounded-2xl border shadow-lg p-3 flex items-center gap-3 text-sm {} {} {}",
                    theme.surface(),
                    theme.line(),
                    theme.text(),
                ),
                onclick: move |_| toast.set(None),
                span { class: "text-lg", "✨" }
                span { class: "flex-1", "{line}" }
            }
        }
    }
}

// ---------- the Vault card ----------

/// "Up next from your stories": the words your stories brought in that you
/// haven't learned yet. Shown at the top of the Vault; empty means hidden.
#[component]
pub fn UpNextCard() -> Element {
    let theme = use_theme();
    // tidy the list first: learned words out, a few waiting ones in
    let waiting = store::write(promote).unwrap_or(0);
    let words: Vec<(String, String)> = store::read(up_next).unwrap_or_default();
    if words.is_empty() {
        return rsx! {};
    }
    let count = words.len();
    let subtitle = if waiting > 0 {
        theme
            .t("{n} words to learn next. More come in as you learn these.")
            .replace("{n}", &count.to_string())
    } else {
        theme.t("{n} words from your stories and songs to learn next.").replace("{n}", &count.to_string())
    };
    rsx! {
        Card {
            tone: Tone::Blue,
            variant: CardVariant::Tinted,
            kicker: theme.t("Up next"),
            title: theme.t("New from your stories and songs"),
            subtitle,
            div { class: "flex flex-wrap gap-2 pt-3",
                for (id , text) in words {
                    span {
                        key: "{id}",
                        class: format!("px-2.5 py-1 rounded-xl text-sm font-semibold border {} {}", theme.surface(), theme.line()),
                        "{text}"
                    }
                }
            }
        }
    }
}
