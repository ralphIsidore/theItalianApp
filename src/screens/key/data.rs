//! Key (Home) reads: graduation, "You can now", phrase of the day, days practised,
//! and when you practise (days x hours, for the Calender component).

use rusqlite::{params, Connection, OptionalExtension, Result};

use crate::shared_data::{term_row, ui_text, TermSummary, TERM_COLUMNS};
use crate::state::Language;

const SETTINGS: &str = include_str!("./../../data/settings.json");

/// The finish line on Home: 80% of the 2,000 most common spoken words.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Graduation {
    /// everyday words you know (familiar or mastered)
    pub known: u32,
    /// how many you need (1,600 by default)
    pub target: u32,
    /// size of the everyday list (2,000)
    pub list_size: u32,
}

impl Graduation {
    /// 0.0 to 1.0 toward the target.
    pub fn progress(&self) -> f32 {
        if self.target == 0 { 0.0 } else { (self.known as f32 / self.target as f32).min(1.0) }
    }
}

pub fn graduation(conn: &Connection) -> Result<Graduation> {
    let settings: serde_json::Value = serde_json::from_str(SETTINGS).unwrap_or_default();
    let rule = &settings["rules"]["graduation"];
    let list_size = rule["listSize"].as_u64().unwrap_or(2000) as u32;
    let share = rule["target"].as_f64().unwrap_or(0.8);
    let known = conn.query_row(
        "SELECT COUNT(*) FROM term_tags g JOIN term_progress p ON p.term_id = g.term_id
         WHERE g.tag = 'everyday' AND p.status IN ('familiar','mastered')",
        [],
        |r| r.get::<_, i64>(0),
    )? as u32;
    Ok(Graduation { known, target: (list_size as f64 * share).round() as u32, list_size })
}

/// One "You can now" line.
#[derive(Clone, PartialEq, Debug)]
pub struct CanDo {
    pub id: String,
    /// the line in the chosen language
    pub label: String,
    /// unlocked but not shown on Home yet: draw a NEW badge
    pub is_new: bool,
}

/// Unlocked "You can now" lines, newest first.
pub fn can_do(conn: &Connection, lang: Language) -> Result<Vec<CanDo>> {
    conn.prepare(
        "SELECT id, label_key, seen_at IS NULL FROM can_do
         WHERE unlocked_at IS NOT NULL ORDER BY unlocked_at DESC",
    )?
    .query_map([], |r| {
        let key: String = r.get(1)?;
        Ok(CanDo { id: r.get(0)?, label: ui_text(lang, &key), is_new: r.get(2)? })
    })?
    .collect()
}

/// Today's phrase, once the day logic has picked one.
pub fn phrase_of_day(conn: &Connection) -> Result<Option<TermSummary>> {
    let sql = format!(
        "SELECT {TERM_COLUMNS} FROM app_days d
         JOIN terms t ON t.id = d.phrase_of_day_term_id
         LEFT JOIN term_progress p ON p.term_id = t.id
         WHERE d.date = (SELECT COALESCE(current_day, date('now','localtime')) FROM clock_guard WHERE id = 1)"
    );
    conn.query_row(&sql, [], term_row).optional()
}

/// One day on the calendar.
#[derive(Clone, PartialEq, Debug)]
pub struct Day {
    pub date: String,
    pub practised: bool,
    pub drop: bool,
    pub is_today: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct PracticeDays {
    /// oldest first, today last, one entry per calendar day (gaps filled in)
    pub days: Vec<Day>,
    /// 0 = Monday ... 6 = Sunday
    pub today_weekday: u8,
}

/// The last `weeks` weeks of days. Days the app wasn't opened count as not practised.
/// Today is the app's own day (clock_guard), so changing the phone's clock doesn't move it.
pub fn practice_days(conn: &Connection, weeks: u32) -> Result<PracticeDays> {
    let span = (weeks.max(1) * 7) as i64 - 1;
    let today: String = conn.query_row(
        "SELECT COALESCE((SELECT current_day FROM clock_guard WHERE id = 1), date('now','localtime'))",
        [],
        |r| r.get(0),
    )?;
    let mut stmt = conn.prepare(
        "WITH RECURSIVE span(day) AS (
             SELECT date(?1, '-' || ?2 || ' days')
             UNION ALL SELECT date(day, '+1 day') FROM span WHERE day < ?1
         )
         SELECT span.day,
                COALESCE(a.practised, 0) = 1 AND a.voided_at IS NULL,
                EXISTS (SELECT 1 FROM surprise_drops s WHERE s.day = span.day AND s.voided_at IS NULL)
         FROM span LEFT JOIN app_days a ON a.date = span.day
         ORDER BY span.day",
    )?;
    let days = stmt
        .query_map(params![today, span], |r| {
            let date: String = r.get(0)?;
            Ok(Day { is_today: date == today, date, practised: r.get(1)?, drop: r.get(2)? })
        })?
        .collect::<Result<Vec<_>>>()?;
    // SQLite: %w is 0 = Sunday. Shift so Monday = 0.
    let sunday_first: i64 = conn.query_row("SELECT CAST(strftime('%w', ?1) AS INTEGER)", params![today], |r| r.get(0))?;
    Ok(PracticeDays { days, today_weekday: ((sunday_first + 6) % 7) as u8 })
}


/// Practice answers per weekday and hour, over the last few weeks.
/// Feeds the `Calender` component (through `data.hours` in app_data.rs).
#[derive(Clone, PartialEq, Debug)]
pub struct HourActivity {
    /// 168 counts: Monday 00:00 first ... Sunday 23:00 (local time)
    pub counts: Vec<u32>,
    pub weeks: u32,
}

impl Default for HourActivity {
    fn default() -> Self {
        Self { counts: vec![0; 168], weeks: 0 }
    }
}

pub fn practice_hours(conn: &Connection, weeks: u32) -> Result<HourActivity> {
    let mut counts = vec![0u32; 168];
    let since = format!("-{} days", weeks.max(1) * 7);
    let mut stmt = conn.prepare(
        "SELECT (CAST(strftime('%w', at, 'localtime') AS INTEGER) + 6) % 7,
                CAST(strftime('%H', at, 'localtime') AS INTEGER),
                COUNT(*)
         FROM practice_events
         WHERE at >= datetime('now', ?1)
         GROUP BY 1, 2",
    )?;
    let rows = stmt.query_map(params![since], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
    })?;
    for row in rows {
        let (day, hour, n) = row?;
        if (0..7).contains(&day) && (0..24).contains(&hour) {
            counts[(day * 24 + hour) as usize] = n as u32;
        }
    }
    Ok(HourActivity { counts, weeks })
}
