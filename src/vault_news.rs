//! What a new story added to your Vault.
//!
//! When a story is saved, its words you haven't learned yet become "up next":
//! a short list at the top of the Vault, newest first, that shrinks as each
//! word turns familiar. A toast says so the moment the story is ready, and the
//! "story ready" card on Books names the new words too.
//!
//! Kept in the meta table: `vault_up_next` (JSON list of term ids) and
//! `vault_last_story` (JSON: the latest story's new words and sentence count).

use dioxus::prelude::*;
use rusqlite::{params, Connection, OptionalExtension, Result, Transaction};

use crate::components::*;
use crate::models::{use_story_writer, StoryJob};
use crate::store;

/// Most words kept in the "up next" list.
const UP_NEXT_MAX: usize = 30;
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

    let mut list: Vec<String> = fresh.iter().map(|(id, _)| id.clone()).collect();
    for id in ids_from(meta_get(tx, "vault_up_next")?) {
        if !list.contains(&id) {
            list.push(id);
        }
    }
    list.truncate(UP_NEXT_MAX);
    meta_set(tx, "vault_up_next", &serde_json::to_string(&list).unwrap_or_else(|_| "[]".into()))?;

    let news = StoryNews {
        new_words: fresh.into_iter().map(|(_, text)| text).collect(),
        sentences: body.split_inclusive(['.', '!', '?']).filter(|s| s.split_whitespace().count() >= 3).count() as u32,
    };
    let saved = serde_json::json!({ "book": book_id, "words": news.new_words, "sentences": news.sentences });
    meta_set(tx, "vault_last_story", &serde_json::to_string(&saved).unwrap_or_default())?;
    Ok(news)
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
    let words: Vec<(String, String)> = store::read(up_next).unwrap_or_default();
    if words.is_empty() {
        return rsx! {};
    }
    let count = words.len();
    let subtitle = theme.t("{n} words from your stories to learn next.").replace("{n}", &count.to_string());
    rsx! {
        Card {
            tone: Tone::Blue,
            variant: CardVariant::Tinted,
            kicker: theme.t("Up next"),
            title: theme.t("New from your stories"),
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
