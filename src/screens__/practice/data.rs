//! Practice reads: chat characters.

use rusqlite::{Connection, Result};

/// Someone to talk to in Practice > Chat.
#[derive(Clone, PartialEq, Debug)]
pub struct ChatCharacter {
    pub id: String,
    pub name: String,
    pub role: String,
    pub scenario: String,
    pub level: Option<String>,
    pub unlocked: bool,
}

pub fn chat_characters(conn: &Connection) -> Result<Vec<ChatCharacter>> {
    conn.prepare("SELECT id, name, role, scenario, level, unlocked_at IS NOT NULL FROM chat_characters ORDER BY rowid")?
        .query_map([], |r| {
            Ok(ChatCharacter {
                id: r.get(0)?,
                name: r.get(1)?,
                role: r.get(2)?,
                scenario: r.get(3)?,
                level: r.get(4)?,
                unlocked: r.get(5)?,
            })
        })?
        .collect()
}
