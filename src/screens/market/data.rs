//! Market reads: your bag with today's value.

use rusqlite::{Connection, Result};

/// One item stack in your bag.
#[derive(Clone, PartialEq, Debug)]
pub struct InventoryItem {
    /// 'object' (noun), 'scroll' (phrase) or 'energy' (verb)
    pub item_kind: String,
    pub term_id: String,
    pub text: String,
    pub quantity: u32,
    /// coins it would sell for today, if a price is set
    pub value: Option<u32>,
}

pub fn inventory(conn: &Connection) -> Result<Vec<InventoryItem>> {
    conn.prepare(
        "SELECT v.item_kind, v.term_id, t.text, v.quantity, v.value
         FROM v_inventory_value_today v JOIN terms t ON t.id = v.term_id
         WHERE v.quantity > 0
         ORDER BY v.item_kind, t.text",
    )?
    .query_map([], |r| {
        Ok(InventoryItem {
            item_kind: r.get(0)?,
            term_id: r.get(1)?,
            text: r.get(2)?,
            quantity: r.get::<_, i64>(3)? as u32,
            value: r.get::<_, Option<i64>>(4)?.map(|v| v as u32),
        })
    })?
    .collect()
}
