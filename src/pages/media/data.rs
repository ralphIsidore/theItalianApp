//! Media reads: the Books, Music and Video lists.

use rusqlite::{Connection, Result};

/// One book in the Books list. Fits a `ListRow` with `cover: true`.
#[derive(Clone, PartialEq, Debug)]
pub struct BookItem {
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    pub level: Option<String>,
    /// 0.0 to 1.0: share of the book's words you know
    pub readiness: Option<f32>,
    /// 'locked' (under 85%), 'stretch' or 'easy' (95%+)
    pub band: Option<String>,
    pub chapters: u32,
    pub chapters_done: u32,
    pub finished: bool,
    /// 'generated', 'imported' or 'remix'
    pub origin: String,
    /// chapter you're on (0 = never opened)
    pub position: u32,
    pub opened: bool,
    /// words left in the open prep plan (locked books)
    pub prep_terms: u32,
}

pub fn books(conn: &Connection) -> Result<Vec<BookItem>> {
    conn.prepare(
        "SELECT b.id, b.title, b.author, b.level, b.readiness, b.readiness_band,
                (SELECT COUNT(*) FROM chapters c WHERE c.book_id = b.id),
                (SELECT COUNT(*) FROM chapters c WHERE c.book_id = b.id AND c.completed_at IS NOT NULL),
                b.finished_at IS NOT NULL, b.origin, CAST(b.position AS INTEGER),
                b.last_opened_at IS NOT NULL,
                (SELECT COUNT(*) FROM prep_plan_terms pt JOIN prep_plans pp ON pp.id = pt.plan_id
                 JOIN term_progress p ON p.term_id = pt.term_id
                 WHERE pp.book_id = b.id AND pp.completed_at IS NULL AND p.status = 'locked')
         FROM books b
         ORDER BY b.finished_at IS NOT NULL, COALESCE(b.last_opened_at, b.created_at) DESC",
    )?
    .query_map([], |r| {
        Ok(BookItem {
            id: r.get(0)?,
            title: r.get(1)?,
            author: r.get(2)?,
            level: r.get(3)?,
            readiness: r.get::<_, Option<f64>>(4)?.map(|v| v as f32),
            band: r.get(5)?,
            chapters: r.get::<_, i64>(6)? as u32,
            chapters_done: r.get::<_, i64>(7)? as u32,
            finished: r.get(8)?,
            origin: r.get(9)?,
            position: r.get::<_, i64>(10)?.max(0) as u32,
            opened: r.get(11)?,
            prep_terms: r.get::<_, i64>(12)? as u32,
        })
    })?
    .collect()
}

/// One song in the Music list. Fits a `ListRow` with a music thumbnail.
#[derive(Clone, PartialEq, Debug)]
pub struct SongItem {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub duration_sec: Option<f32>,
    pub times_played: u32,
}

pub fn songs(conn: &Connection) -> Result<Vec<SongItem>> {
    conn.prepare(
        "SELECT id, title, artist, duration_sec, times_played FROM songs
         ORDER BY COALESCE(last_played_at, created_at) DESC",
    )?
    .query_map([], |r| {
        Ok(SongItem {
            id: r.get(0)?,
            title: r.get(1)?,
            artist: r.get(2)?,
            duration_sec: r.get::<_, Option<f64>>(3)?.map(|v| v as f32),
            times_played: r.get::<_, i64>(4)? as u32,
        })
    })?
    .collect()
}

/// One video in the Video list. Fits a `MediaCard`.
#[derive(Clone, PartialEq, Debug)]
pub struct VideoItem {
    pub id: String,
    pub title: String,
    pub channel: Option<String>,
    /// 'generated', 'imported' or 'link'
    pub origin: String,
    /// 0.0 to 1.0 of the way through, if the length is known
    pub progress: Option<f32>,
    pub finished: bool,
    /// file path, or the web address for a link
    pub location: String,
    /// 'youtube.com' ... for links
    pub site: Option<String>,
}

pub fn videos(conn: &Connection) -> Result<Vec<VideoItem>> {
    conn.prepare(
        "SELECT id, title, channel, origin,
                CASE WHEN duration_sec > 0 THEN position_sec / duration_sec END,
                finished_at IS NOT NULL, location, site
         FROM videos
         ORDER BY finished_at IS NOT NULL, COALESCE(last_watched_at, created_at) DESC",
    )?
    .query_map([], |r| {
        Ok(VideoItem {
            id: r.get(0)?,
            title: r.get(1)?,
            channel: r.get(2)?,
            origin: r.get(3)?,
            progress: r.get::<_, Option<f64>>(4)?.map(|v| v.clamp(0.0, 1.0) as f32),
            finished: r.get(5)?,
            location: r.get(6)?,
            site: r.get(7)?,
        })
    })?
    .collect()
}
