//! Market: today's prices, your bag, selling, the shop and the wishlist.
//!
//! Reads take `&Connection` (call through `store::read`), writes take
//! `&Transaction` (call through `store::write`). Every number comes from
//! `data/economy.json`.

use std::sync::OnceLock;

use rusqlite::{params, Connection, OptionalExtension, Result, Transaction};
use serde_json::Value;

const ECONOMY_JSON: &str = include_str!("./../../data/economy.json");

/// The three item kinds, in the order the screen shows them.
pub const KINDS: [&str; 3] = ["object", "scroll", "energy"];

fn economy() -> &'static Value {
    static ECONOMY: OnceLock<Value> = OnceLock::new();
    ECONOMY.get_or_init(|| serde_json::from_str(ECONOMY_JSON).unwrap_or(Value::Null))
}

fn num(v: &Value, fallback: f64) -> f64 {
    v.as_f64().unwrap_or(fallback)
}

fn now(conn: &Connection) -> Result<String> {
    conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')", [], |r| r.get(0))
}

fn today(conn: &Connection) -> Result<String> {
    conn.query_row("SELECT date('now','localtime')", [], |r| r.get(0))
}

fn coins(conn: &Connection) -> Result<u32> {
    conn.query_row("SELECT coins FROM player WHERE id = 1", [], |r| r.get::<_, i64>(0))
        .map(|c| c.max(0) as u32)
}

// ─── Daily prices ──────────────────────────────────────────────────────────

/// A small random generator seeded with a string, so a day's prices are the
/// same every time they are worked out (economy.market.seed).
pub struct DayRng(u64);

impl DayRng {
    pub fn new(seed: &str) -> Self {
        // FNV-1a over the seed text
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in seed.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        DayRng(h)
    }

    /// A number in [0, 1).
    pub fn next(&mut self) -> f64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Today's base price for a kind: basePrice × (1 ± up to dailySwing), at least 1.
pub fn base_price(base: f64, swing: f64, roll: f64) -> u32 {
    (base * (1.0 + swing * (2.0 * roll - 1.0))).round().max(1.0) as u32
}

/// Which item a term drops, if any: noun → object, phrase or idiom → scroll, verb → energy.
pub fn item_kind(term_type: &str, part_of_speech: &str) -> Option<&'static str> {
    match (term_type, part_of_speech) {
        ("phrase", _) | ("idiom", _) => Some("scroll"),
        ("word", "noun") => Some("object"),
        ("word", "verb") => Some("energy"),
        _ => None,
    }
}

/// Write today's prices once per day. Returns true if it wrote them now.
///
/// A base row per kind (`term_id = '*'`), and a row for every mastered term
/// that can drop an item (base × levelMultiplier). `hotTermsPerDay` of those
/// are hot: price × hotMultiplier.
/// Call it when the Market opens: `store::write(data::ensure_prices_today)`.
pub fn ensure_prices_today(tx: &Transaction) -> Result<bool> {
    let day = today(tx)?;
    let done: i64 = tx.query_row(
        "SELECT COUNT(*) FROM market_prices WHERE date = ?1",
        params![day],
        |r| r.get(0),
    )?;
    if done > 0 {
        return Ok(false);
    }

    let market = &economy()["market"];
    let swing = num(&market["dailySwing"], 0.3);
    let hot_count = num(&market["hotTermsPerDay"], 3.0) as usize;
    let hot_mult = num(&market["hotMultiplier"], 2.0);
    let mut rng = DayRng::new(&day);

    let mut bases = [0u32; 3];
    for (i, kind) in KINDS.iter().enumerate() {
        bases[i] = base_price(num(&market["basePrice"][*kind], 5.0), swing, rng.next());
        tx.execute(
            "INSERT INTO market_prices (date, item_kind, term_id, price, is_hot) VALUES (?1, ?2, '*', ?3, 0)",
            params![day, kind, bases[i]],
        )?;
    }

    // mastered terms that can drop an item, in a stable order
    let mut terms: Vec<(String, &'static str, f64)> = Vec::new();
    {
        let mut stmt = tx.prepare(
            "SELECT t.id, t.type, t.part_of_speech, COALESCE(t.level, 'A1')
             FROM terms t JOIN term_progress p ON p.term_id = t.id
             WHERE p.status = 'mastered' AND t.type <> 'helper'
             ORDER BY t.id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (id, ty, pos, level) = row?;
            if let Some(kind) = item_kind(&ty, &pos) {
                terms.push((id, kind, num(&market["levelMultiplier"][level.as_str()], 1.0)));
            }
        }
    }

    // pick the hot ones: a seeded shuffle, first `hot_count`
    let mut order: Vec<usize> = (0..terms.len()).collect();
    for i in (1..order.len()).rev() {
        let j = (rng.next() * (i + 1) as f64) as usize;
        order.swap(i, j.min(i));
    }
    let hot: Vec<usize> = order.into_iter().take(hot_count).collect();

    for (i, (id, kind, mult)) in terms.iter().enumerate() {
        let base = bases[KINDS.iter().position(|k| k == kind).unwrap_or(0)] as f64;
        let is_hot = hot.contains(&i);
        let price = (base * mult * if is_hot { hot_mult } else { 1.0 }).round().max(1.0) as u32;
        tx.execute(
            "INSERT INTO market_prices (date, item_kind, term_id, price, is_hot) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![day, kind, id, price, is_hot as i64],
        )?;
    }
    Ok(true)
}

// ─── Reads ─────────────────────────────────────────────────────────────────

/// One item stack in your bag.
#[derive(Clone, PartialEq, Debug)]
pub struct InventoryItem {
    /// 'object' (noun), 'scroll' (phrase) or 'energy' (verb)
    pub item_kind: String,
    pub term_id: String,
    pub text: String,
    pub quantity: u32,
    /// coins one sells for today, if a price is set
    pub unit_price: Option<u32>,
    /// coins the whole stack sells for today
    pub value: Option<u32>,
    pub is_hot: bool,
}

pub fn inventory(conn: &Connection) -> Result<Vec<InventoryItem>> {
    conn.prepare(
        "SELECT v.item_kind, v.term_id, t.text, v.quantity, v.unit_price, v.value,
                COALESCE((SELECT is_hot FROM market_prices m
                          WHERE m.date = date('now','localtime') AND m.item_kind = v.item_kind
                            AND m.term_id = v.term_id), 0)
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
            unit_price: r.get::<_, Option<i64>>(4)?.map(|v| v as u32),
            value: r.get::<_, Option<i64>>(5)?.map(|v| v as u32),
            is_hot: r.get::<_, i64>(6)? == 1,
        })
    })?
    .collect()
}

/// A hot term today: practise it for extra coins.
#[derive(Clone, PartialEq, Debug)]
pub struct HotItem {
    pub item_kind: String,
    pub term_id: String,
    pub text: String,
    pub price: u32,
    /// how many you hold right now
    pub owned: u32,
}

pub fn hot_today(conn: &Connection) -> Result<Vec<HotItem>> {
    conn.prepare(
        "SELECT m.item_kind, m.term_id, t.text, m.price, COALESCE(i.quantity, 0)
         FROM market_prices m
         JOIN terms t ON t.id = m.term_id
         LEFT JOIN inventory i ON i.item_kind = m.item_kind AND i.term_id = m.term_id
         WHERE m.date = date('now','localtime') AND m.is_hot = 1
         ORDER BY m.price DESC, t.text",
    )?
    .query_map([], |r| {
        Ok(HotItem {
            item_kind: r.get(0)?,
            term_id: r.get(1)?,
            text: r.get(2)?,
            price: r.get::<_, i64>(3)? as u32,
            owned: r.get::<_, i64>(4)? as u32,
        })
    })?
    .collect()
}

/// Something in the shop.
#[derive(Clone, PartialEq, Debug)]
pub struct ShopItem {
    /// unlockable id, or 'lootBox', 'extraGeneration.song', 'lifeline'
    pub key: String,
    /// 'voice', 'theme', 'phrase_pack', 'bonus_chapter', 'lootBox', 'extraGeneration', 'lifeline'
    pub category: String,
    /// Italian name for unlockables; for the rest, the English label to translate
    pub name: String,
    pub price: u32,
    pub owned: bool,
    /// false while buying it isn't built yet (loot boxes, extra generations, lifelines)
    pub on_sale: bool,
    pub pinned: bool,
}

/// The shop, in the order the screen shows it. Free default unlockables are left out.
pub fn shop(conn: &Connection) -> Result<Vec<ShopItem>> {
    let owned: Vec<String> = conn
        .prepare("SELECT unlockable_id FROM unlockables_owned WHERE used_at IS NULL")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;
    let pinned: Vec<String> = conn
        .prepare("SELECT item_key FROM wishlist WHERE achieved_at IS NULL")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;

    let e = economy();
    let mut items = Vec::new();
    let mut add = |key: String, category: &str, name: String, price: u32, owned: bool, on_sale: bool| {
        let pinned = pinned.contains(&key);
        items.push(ShopItem { key, category: category.to_string(), name, price, owned, on_sale, pinned });
    };

    add("lootBox".into(), "lootBox", "Loot box".into(), num(&e["prices"]["lootBox"], 50.0) as u32, false, false);
    add("lifeline".into(), "lifeline", "Extra lifeline".into(), num(&e["prices"]["lifeline"], 15.0) as u32, false, false);
    for (kind, label) in [
        ("song", "Extra song"),
        ("story", "Extra story"),
        ("chapter", "Extra chapter"),
        ("video", "Extra video"),
        ("audiobook", "Extra audiobook"),
    ] {
        let price = &e["prices"]["extraGeneration"][kind];
        if price.as_f64().is_some() {
            add(format!("extraGeneration.{kind}"), "extraGeneration", label.into(), num(price, 40.0) as u32, false, false);
        }
    }

    if let Some(list) = e["unlockables"].as_array() {
        for u in list {
            let (Some(id), Some(category), Some(name)) =
                (u["id"].as_str(), u["category"].as_str(), u["name"].as_str())
            else {
                continue;
            };
            if u["owned_by_default"].as_bool() == Some(true) {
                continue;
            }
            let owned = owned.iter().any(|o| o == id);
            add(id.to_string(), category, name.to_string(), num(&u["price"], 0.0) as u32, owned, true);
        }
    }
    Ok(items)
}

/// A pinned shop item and how close you are.
#[derive(Clone, PartialEq, Debug)]
pub struct WishItem {
    pub item: ShopItem,
    /// coins still needed (0 = you can buy it now)
    pub to_go: u32,
    /// what to sell to get there, hot items first
    pub plan: Vec<PlanStep>,
}

/// Sell `quantity` of this item for `coins`.
#[derive(Clone, PartialEq, Debug)]
pub struct PlanStep {
    pub item_kind: String,
    pub term_id: String,
    pub text: String,
    pub quantity: u32,
    pub coins: u32,
}

/// The fewest sales that cover `need` coins: hot items first, then the
/// highest price. Empty if `need` is 0 or the bag can't cover it.
pub fn sell_plan(bag: &[InventoryItem], need: u32) -> Vec<PlanStep> {
    if need == 0 {
        return Vec::new();
    }
    let mut stacks: Vec<&InventoryItem> = bag.iter().filter(|i| i.unit_price.unwrap_or(0) > 0).collect();
    stacks.sort_by(|a, b| b.is_hot.cmp(&a.is_hot).then(b.unit_price.cmp(&a.unit_price)));

    let mut plan = Vec::new();
    let mut got = 0u32;
    for s in stacks {
        let price = s.unit_price.unwrap_or(0);
        let want = (need - got).div_ceil(price).min(s.quantity);
        if want == 0 {
            continue;
        }
        got += want * price;
        plan.push(PlanStep {
            item_kind: s.item_kind.clone(),
            term_id: s.term_id.clone(),
            text: s.text.clone(),
            quantity: want,
            coins: want * price,
        });
        if got >= need {
            return plan;
        }
    }
    Vec::new()
}

pub fn wishlist(conn: &Connection) -> Result<Vec<WishItem>> {
    let have = coins(conn)?;
    let bag = inventory(conn)?;
    Ok(shop(conn)?
        .into_iter()
        .filter(|i| i.pinned)
        .map(|item| {
            let to_go = item.price.saturating_sub(have);
            let plan = sell_plan(&bag, to_go);
            WishItem { item, to_go, plan }
        })
        .collect())
}

// ─── Writes ────────────────────────────────────────────────────────────────

/// Sell up to `quantity` of one stack at today's price. Returns the coins earned.
/// Selling never changes the term's status: the word stays mastered.
pub fn sell(tx: &Transaction, item_kind: &str, term_id: &str, quantity: u32) -> Result<u32> {
    ensure_prices_today(tx)?;
    let row: Option<(i64, Option<i64>)> = tx
        .query_row(
            "SELECT quantity, unit_price FROM v_inventory_value_today WHERE item_kind = ?1 AND term_id = ?2",
            params![item_kind, term_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((held, Some(price))) = row else { return Ok(0) };
    let n = (quantity as i64).min(held);
    if n <= 0 {
        return Ok(0);
    }
    let earned = n * price;
    let at = now(tx)?;
    tx.execute(
        "UPDATE inventory SET quantity = quantity - ?1 WHERE item_kind = ?2 AND term_id = ?3",
        params![n, item_kind, term_id],
    )?;
    tx.execute("UPDATE player SET coins = coins + ?1 WHERE id = 1", params![earned])?;
    tx.execute(
        "INSERT INTO ledger (at, action, item_kind, term_id, quantity, coins_delta)
         VALUES (?1, 'sell', ?2, ?3, ?4, ?5)",
        params![at, item_kind, term_id, -n, earned],
    )?;
    Ok(earned as u32)
}

/// Sell every stack of one kind, or of every kind with `None`. Returns the coins earned.
pub fn sell_all(tx: &Transaction, item_kind: Option<&str>) -> Result<u32> {
    let stacks: Vec<(String, String, i64)> = tx
        .prepare(
            "SELECT item_kind, term_id, quantity FROM inventory
             WHERE quantity > 0 AND (?1 IS NULL OR item_kind = ?1)",
        )?
        .query_map(params![item_kind], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_>>()?;
    let mut earned = 0;
    for (kind, term, n) in stacks {
        earned += sell(tx, &kind, &term, n as u32)?;
    }
    Ok(earned)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BuyResult {
    Bought,
    NotEnoughCoins,
    AlreadyOwned,
    /// not an unlockable, or not on sale yet
    NotForSale,
}

/// Buy a shop unlockable (voice, theme, phrase pack, bonus chapter token).
/// Coins never go below 0. A pinned item is marked achieved.
pub fn buy(tx: &Transaction, key: &str) -> Result<BuyResult> {
    let Some(item) = shop(tx)?.into_iter().find(|i| i.key == key) else {
        return Ok(BuyResult::NotForSale);
    };
    if !item.on_sale {
        return Ok(BuyResult::NotForSale);
    }
    if item.owned {
        return Ok(BuyResult::AlreadyOwned);
    }
    if coins(tx)? < item.price {
        return Ok(BuyResult::NotEnoughCoins);
    }
    let at = now(tx)?;
    tx.execute("UPDATE player SET coins = coins - ?1 WHERE id = 1", params![item.price])?;
    // a used consumable (bonus chapter token) can be bought again
    tx.execute(
        "INSERT INTO unlockables_owned (unlockable_id, acquired_at, via) VALUES (?1, ?2, 'shop')
         ON CONFLICT(unlockable_id) DO UPDATE SET acquired_at = excluded.acquired_at, via = 'shop', used_at = NULL",
        params![key, at],
    )?;
    tx.execute(
        "INSERT INTO ledger (at, action, quantity, coins_delta, ref_type, ref_id)
         VALUES (?1, 'buy', 1, ?2, 'shop_item', ?3)",
        params![at, -(item.price as i64), key],
    )?;
    tx.execute(
        "UPDATE wishlist SET achieved_at = ?1 WHERE item_key = ?2 AND achieved_at IS NULL",
        params![at, key],
    )?;
    Ok(BuyResult::Bought)
}

/// Pin or unpin a shop item. Returns false if the wishlist is full (maxPinned).
pub fn toggle_pin(tx: &Transaction, key: &str) -> Result<bool> {
    let removed = tx.execute(
        "DELETE FROM wishlist WHERE item_key = ?1 AND achieved_at IS NULL",
        params![key],
    )?;
    if removed > 0 {
        return Ok(true);
    }
    let pinned: i64 = tx.query_row("SELECT COUNT(*) FROM wishlist WHERE achieved_at IS NULL", [], |r| r.get(0))?;
    if pinned >= num(&economy()["wishlist"]["maxPinned"], 3.0) as i64 {
        return Ok(false);
    }
    let at = now(tx)?;
    // pinning again after buying it starts a fresh pin
    tx.execute(
        "INSERT INTO wishlist (item_key, pinned_at) VALUES (?1, ?2)
         ON CONFLICT(item_key) DO UPDATE SET pinned_at = excluded.pinned_at, achieved_at = NULL",
        params![key, at],
    )?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(term: &str, qty: u32, price: u32, hot: bool) -> InventoryItem {
        InventoryItem {
            item_kind: "object".into(),
            term_id: term.into(),
            text: term.into(),
            quantity: qty,
            unit_price: Some(price),
            value: Some(qty * price),
            is_hot: hot,
        }
    }

    #[test]
    fn same_day_same_prices() {
        let a: Vec<f64> = { let mut r = DayRng::new("2026-12-25"); (0..5).map(|_| r.next()).collect() };
        let b: Vec<f64> = { let mut r = DayRng::new("2026-12-25"); (0..5).map(|_| r.next()).collect() };
        let c: Vec<f64> = { let mut r = DayRng::new("2026-12-26"); (0..5).map(|_| r.next()).collect() };
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.iter().all(|x| (0.0..1.0).contains(x)));
    }

    #[test]
    fn base_price_stays_in_the_swing() {
        assert_eq!(base_price(5.0, 0.3, 0.0), 4); // 3.5 rounds to 4
        assert_eq!(base_price(5.0, 0.3, 0.5), 5);
        assert_eq!(base_price(15.0, 0.3, 0.999_999), 19); // just under 15 × 1.3
        assert_eq!(base_price(1.0, 0.9, 0.0), 1); // never 0
    }

    #[test]
    fn kinds_follow_part_of_speech() {
        assert_eq!(item_kind("word", "noun"), Some("object"));
        assert_eq!(item_kind("word", "verb"), Some("energy"));
        assert_eq!(item_kind("idiom", "phrase"), Some("scroll"));
        assert_eq!(item_kind("word", "adjective"), None);
        assert_eq!(item_kind("helper", "article"), None);
    }

    #[test]
    fn plan_sells_hot_items_first() {
        let bag = vec![stack("la chiave", 5, 10, false), stack("il mare", 2, 8, true)];
        let plan = sell_plan(&bag, 20);
        assert_eq!(plan.len(), 2);
        assert_eq!((plan[0].term_id.as_str(), plan[0].quantity), ("il mare", 2));
        assert_eq!((plan[1].term_id.as_str(), plan[1].quantity), ("la chiave", 1));
    }

    #[test]
    fn plan_is_empty_when_bag_cannot_cover_it() {
        let bag = vec![stack("la chiave", 1, 10, false)];
        assert!(sell_plan(&bag, 50).is_empty());
        assert!(sell_plan(&bag, 0).is_empty());
    }
}
