//! Market: today's prices, your bag, selling, the shop and the wishlist.
//!
//! Reads take `&Connection` (call through `store::read`), writes take
//! `&Transaction` (call through `store::write`). Every number comes from
//! `data/economy.json`.

use std::collections::HashSet;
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
    /// an owned voice or theme that's the one in use now
    pub active: bool,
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
    let in_use: Vec<String> = LOOKS.iter().map(|c| active(conn, c)).collect();
    let mut items = Vec::new();
    let mut add = |key: String, category: &str, name: String, price: u32, owned: bool, on_sale: bool| {
        let pinned = pinned.contains(&key);
        let active = owned && in_use.contains(&key);
        items.push(ShopItem { key, category: category.to_string(), name, price, owned, active, on_sale, pinned });
    };

    add("lootBox".into(), "lootBox", "Loot box".into(), num(&e["prices"]["lootBox"], 50.0) as u32, false, true);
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
            // bonus chapters need story continuation, which isn't built yet
            let on_sale = category != "bonus_chapter";
            add(id.to_string(), category, name.to_string(), num(&u["price"], 0.0) as u32, owned, on_sale);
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

#[derive(Clone, PartialEq, Debug)]
pub enum BuyResult {
    Bought,
    NotEnoughCoins,
    AlreadyOwned,
    /// not an unlockable, or not on sale yet
    NotForSale,
    /// an owned voice or theme, now the one in use
    Activated,
    /// a loot box, bought and opened
    Opened(BoxReward),
}

/// Buy a shop unlockable (voice, theme, phrase pack, bonus chapter token).
/// Coins never go below 0. A pinned item is marked achieved.
pub fn buy(tx: &Transaction, key: &str) -> Result<BuyResult> {
    // a loot box is opened as soon as it's bought
    if key == "lootBox" {
        let price = num(&economy()["prices"]["lootBox"], 50.0) as u32;
        if coins(tx)? < price {
            return Ok(BuyResult::NotEnoughCoins);
        }
        tx.execute("UPDATE player SET coins = coins - ?1 WHERE id = 1", params![price])?;
        let reward = open_box(tx, price)?;
        return Ok(BuyResult::Opened(reward));
    }
    let Some(item) = shop(tx)?.into_iter().find(|i| i.key == key) else {
        return Ok(BuyResult::NotForSale);
    };
    if !item.on_sale {
        return Ok(BuyResult::NotForSale);
    }
    if item.owned {
        // tapping an owned voice or theme puts it to use
        if is_look(&item.category) {
            set_active(tx, &item.category, key)?;
            return Ok(BuyResult::Activated);
        }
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
    // what you buy works straight away
    unlock(tx, &item.category, key)?;
    Ok(BuyResult::Bought)
}

// ---------- what you buy works straight away ----------

/// The phrase packs' contents, built into the app. The "secret-" ones are
/// never in the shop: only loot boxes give them.
const PACKS: &[(&str, &str)] = &[
    ("pack-restaurant", include_str!("./../../data/packs/restaurant.json")),
    ("pack-travel", include_str!("./../../data/packs/travel.json")),
    ("pack-job-interview", include_str!("./../../data/packs/job-interview.json")),
    ("secret-nonna", include_str!("./../../data/packs/secret-nonna.json")),
    ("secret-mercato", include_str!("./../../data/packs/secret-mercato.json")),
    ("secret-dottore", include_str!("./../../data/packs/secret-dottore.json")),
    ("secret-stadio", include_str!("./../../data/packs/secret-stadio.json")),
    ("secret-bar", include_str!("./../../data/packs/secret-bar.json")),
    ("secret-proverbi", include_str!("./../../data/packs/secret-proverbi.json")),
    ("secret-modi", include_str!("./../../data/packs/secret-modi.json")),
    ("secret-citta", include_str!("./../../data/packs/secret-citta.json")),
];

/// Put something just bought to use: a phrase pack's phrases join your words
/// (Vault shelf, speaking practice), a voice or theme becomes the one in use.
pub fn unlock(tx: &Transaction, category: &str, key: &str) -> Result<()> {
    match category {
        "phrase_pack" => add_pack(tx, key).map(|_| ()),
        c if is_look(c) => set_active(tx, category, key),
        _ => Ok(()),
    }
}

/// Every phrase pack you own, added if it isn't yet (packs bought before this
/// worked, or a pack that grew). Safe to run at every launch.
pub fn apply_owned_packs(tx: &Transaction) -> Result<u32> {
    let owned: Vec<String> = tx
        .prepare("SELECT unlockable_id FROM unlockables_owned WHERE unlockable_id LIKE 'pack-%' OR unlockable_id LIKE 'secret-%'")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;
    let mut added = 0;
    for pack in owned {
        added += add_pack(tx, &pack)?;
    }
    Ok(added)
}

/// Add a phrase pack: each phrase becomes a term you're learning (shown on
/// the pack's own Vault shelf and used in speaking practice), and each word
/// in it is linked, added as a new word if the app didn't know it.
/// Returns how many phrases were new.
pub fn add_pack(tx: &Transaction, pack_id: &str) -> Result<u32> {
    let Some((_, json)) = PACKS.iter().find(|(id, _)| *id == pack_id) else { return Ok(0) };
    let pack: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    let name = pack["name"].as_str().unwrap_or(pack_id).to_string();
    let at = now(tx)?;

    // the pack's shelf: one tier, open now, first in the Vault
    let theme_id = format!("theme-{pack_id}");
    let shelf_id = format!("shelf-{pack_id}-t1");
    tx.execute(
        "INSERT OR IGNORE INTO shelf_themes (id, name, kind, sort_order, created_at) VALUES (?1, ?2, 'source', -1, ?3)",
        params![theme_id, name, at],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO shelves (id, theme_id, tier, unlocked_at, created_at) VALUES (?1, ?2, 1, ?3, ?3)",
        params![shelf_id, theme_id, at],
    )?;

    let mut added = 0;
    let mut new_words = 0u32;
    for phrase in pack["phrases"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let Some(text) = phrase["text"].as_str() else { continue };
        let level = phrase["level"].as_str();
        let tokens = crate::library::tokenize(text);
        let normalized: String = tokens
            .iter()
            .map(|t| t.word.chars().map(plain_letter).collect::<String>())
            .collect::<Vec<_>>()
            .join(" ");
        // the same phrase may already be in the word list
        let existing: Option<String> = tx
            .query_row(
                "SELECT id FROM terms WHERE (type IN ('phrase', 'idiom') AND (normalized = ?1 OR lower(text) = lower(?2)))
                    OR (normalized = ?1 AND part_of_speech = 'phrase') LIMIT 1",
                params![normalized, text],
                |r| r.get(0),
            )
            .optional()?;
        let id = match existing {
            Some(id) => id,
            None => {
                let base = format!("phr-{}", crate::library::slug(text));
                let mut id = base.clone();
                let mut n = 2;
                while tx.query_row("SELECT 1 FROM terms WHERE id = ?1", params![id], |_| Ok(())).optional()?.is_some() {
                    id = format!("{base}-{n}");
                    n += 1;
                }
                // OR IGNORE: never let a clash with a word-list phrase stop the purchase
                added += tx.execute(
                    "INSERT OR IGNORE INTO terms (id, type, text, normalized, part_of_speech, level, level_source, created_at)
                     VALUES (?1, 'phrase', ?2, ?3, 'phrase', ?4, 'manual', ?5)",
                    params![id, text, normalized, level, at],
                )? as u32;
                tx.query_row(
                    "SELECT id FROM terms WHERE id = ?1 OR (normalized = ?2 AND part_of_speech = 'phrase') ORDER BY id = ?1 DESC LIMIT 1",
                    params![id, normalized],
                    |r| r.get(0),
                )?
            }
        };
        // bought means unlocked: it starts on your Learning tab
        tx.execute(
            "INSERT INTO term_progress (term_id, status, understanding_points, updated_at) VALUES (?1, 'locked', 0.5, ?2)
             ON CONFLICT(term_id) DO UPDATE SET understanding_points = MAX(understanding_points, 0.5)",
            params![id, at],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO term_sources (term_id, source_type, source_id, added_at) VALUES (?1, 'phrase_pack', ?2, ?3)",
            params![id, pack_id, at],
        )?;
        tx.execute("INSERT OR IGNORE INTO shelf_terms (shelf_id, term_id) VALUES (?1, ?2)", params![shelf_id, id])?;
        // its words, in order (only the first time)
        let has_parts: i64 =
            tx.query_row("SELECT COUNT(*) FROM term_components WHERE phrase_term_id = ?1", params![id], |r| r.get(0))?;
        if has_parts == 0 {
            for (pos, token) in tokens.iter().enumerate() {
                let word_id = word_term(tx, &token.word, &at, &mut new_words)?;
                tx.execute(
                    "INSERT OR IGNORE INTO term_components (phrase_term_id, position, word_term_id) VALUES (?1, ?2, ?3)",
                    params![id, pos as i64, word_id],
                )?;
            }
        }
    }
    Ok(added)
}

// ---------- loot boxes ----------

/// What a loot box gave you.
#[derive(Clone, PartialEq, Debug)]
pub enum BoxReward {
    /// the box's price times `multiplier`
    Coins { amount: u32, multiplier: u32 },
    /// a secret phrase pack (Italian name), now on its own Vault shelf
    Pack { id: String, name: String },
    /// a shop voice, theme or phrase pack you didn't own (Italian name)
    Unlock { key: String, name: String, category: String },
}

fn rarity_seed() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    time ^ COUNTER.fetch_add(0x632b_e59b_d9b4_e019, Ordering::Relaxed)
}

/// Pick an index by weight, from a 0..1 number.
fn pick_weighted(weights: &[u32], roll: f64) -> Option<usize> {
    let total: u32 = weights.iter().sum();
    if total == 0 {
        return None;
    }
    let mut at = roll * total as f64;
    for (i, w) in weights.iter().enumerate() {
        if at < *w as f64 {
            return Some(i);
        }
        at -= *w as f64;
    }
    weights.iter().rposition(|w| *w > 0)
}

fn pack_name(pack_id: &str) -> String {
    PACKS
        .iter()
        .find(|(id, _)| *id == pack_id)
        .and_then(|(_, json)| serde_json::from_str::<Value>(json).ok())
        .and_then(|v| v["name"].as_str().map(str::to_string))
        .unwrap_or_else(|| pack_id.to_string())
}

fn level_rank(level: &str) -> u8 {
    match level { "A1" => 1, "A2" => 2, "B1" => 3, "B2" => 4, "C1" => 5, "C2" => 6, _ => 1 }
}

/// Secret packs you don't own yet; the ones near your level first.
fn secret_packs_left(conn: &Connection) -> Result<Vec<String>> {
    let owned: HashSet<String> = conn
        .prepare("SELECT unlockable_id FROM unlockables_owned")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;
    let mine: String = conn
        .query_row(
            "SELECT COALESCE(MAX(t.level), 'A1') FROM terms t JOIN term_progress p ON p.term_id = t.id
             WHERE p.status IN ('familiar', 'mastered') AND t.level IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "A1".into());
    let mine = level_rank(&mine);
    let left: Vec<(&str, u8)> = PACKS
        .iter()
        .filter(|(id, _)| id.starts_with("secret-") && !owned.contains(*id))
        .map(|(id, json)| {
            // the pack's easiest phrase level
            let easiest = serde_json::from_str::<Value>(json)
                .ok()
                .and_then(|v| v["phrases"].as_array().map(|a| a.iter().filter_map(|p| p["level"].as_str()).map(level_rank).min().unwrap_or(1)))
                .unwrap_or(1);
            (*id, easiest)
        })
        .collect();
    let near: Vec<String> = left.iter().filter(|(_, l)| *l <= mine + 1).map(|(id, _)| id.to_string()).collect();
    Ok(if near.is_empty() { left.iter().map(|(id, _)| id.to_string()).collect() } else { near })
}

/// Shop voices, themes and phrase packs you don't own yet: (key, category, Italian name).
fn surprises_left(conn: &Connection) -> Result<Vec<(String, String, String)>> {
    Ok(shop(conn)?
        .into_iter()
        .filter(|i| !i.owned && i.on_sale && (is_look(&i.category) || i.category == "phrase_pack"))
        .map(|i| (i.key, i.category, i.name))
        .collect())
}

/// The odds the Market shows, in percent: (coins, secret pack, surprise).
/// An outcome with nothing left to give drops out (a box never repeats).
pub fn box_odds(conn: &Connection) -> Result<(u32, u32, u32)> {
    let outcomes = &economy()["lootBox"]["outcomes"];
    let weight = |kind: &str, fallback: f64| -> u32 {
        outcomes
            .as_array()
            .and_then(|a| a.iter().find(|o| o["type"].as_str() == Some(kind)))
            .map(|o| num(&o["weight"], fallback) as u32)
            .unwrap_or(fallback as u32)
    };
    let coins = weight("coins", 45.0);
    let pack = if secret_packs_left(conn)?.is_empty() { 0 } else { weight("secret_pack", 35.0) };
    let surprise = if surprises_left(conn)?.is_empty() { 0 } else { weight("surprise", 20.0) };
    let total = (coins + pack + surprise).max(1);
    let pct = |w: u32| (w * 100 + total / 2) / total;
    Ok((pct(coins), pct(pack), 100u32.saturating_sub(pct(coins) + pct(pack)).min(if surprise == 0 { 0 } else { 100 })))
}

/// Open a box. `paid` is what it cost (0 for an earned box, which is taken
/// from the boxes waiting). Never gives something you already own.
pub fn open_box(tx: &Transaction, paid: u32) -> Result<BoxReward> {
    let at = now(tx)?;
    let price = num(&economy()["prices"]["lootBox"], 50.0) as u32;
    tx.execute(
        "INSERT INTO ledger (at, action, quantity, coins_delta, ref_type, ref_id) VALUES (?1, 'lootbox_open', 1, ?2, 'lootbox', ?3)",
        params![at, -(paid as i64), if paid > 0 { "bought" } else { "earned" }],
    )?;

    let mut seed = rarity_seed();
    let mut roll = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let packs = secret_packs_left(tx)?;
    let surprises = surprises_left(tx)?;
    let outcomes = &economy()["lootBox"]["outcomes"];
    let find = |kind: &str| outcomes.as_array().and_then(|a| a.iter().find(|o| o["type"].as_str() == Some(kind)).cloned());
    let w = |kind: &str, fallback: f64| find(kind).map(|o| num(&o["weight"], fallback) as u32).unwrap_or(fallback as u32);
    let weights = [
        w("coins", 45.0),
        if packs.is_empty() { 0 } else { w("secret_pack", 35.0) },
        if surprises.is_empty() { 0 } else { w("surprise", 20.0) },
    ];

    let reward = match pick_weighted(&weights, roll()) {
        Some(1) => {
            let id = packs[((roll() * packs.len() as f64) as usize).min(packs.len() - 1)].clone();
            tx.execute(
                "INSERT OR IGNORE INTO unlockables_owned (unlockable_id, acquired_at, via) VALUES (?1, ?2, 'lootbox')",
                params![id, at],
            )?;
            add_pack(tx, &id)?;
            BoxReward::Pack { name: pack_name(&id), id }
        }
        Some(2) => {
            let (key, category, name) = surprises[((roll() * surprises.len() as f64) as usize).min(surprises.len() - 1)].clone();
            tx.execute(
                "INSERT OR IGNORE INTO unlockables_owned (unlockable_id, acquired_at, via) VALUES (?1, ?2, 'lootbox')",
                params![key, at],
            )?;
            // a pack works at once; a voice or theme waits for you to tap Use
            if category == "phrase_pack" {
                add_pack(tx, &key)?;
            }
            BoxReward::Unlock { key, name, category }
        }
        _ => {
            let table: Vec<(u32, u32)> = find("coins")
                .and_then(|o| o["multipliers"].as_array().map(|a| a.iter().map(|m| (num(&m["x"], 1.0) as u32, num(&m["weight"], 1.0) as u32)).collect()))
                .unwrap_or_else(|| vec![(1, 40), (2, 35), (4, 20), (10, 5)]);
            let weights: Vec<u32> = table.iter().map(|(_, w)| *w).collect();
            let multiplier = pick_weighted(&weights, roll()).map(|i| table[i].0).unwrap_or(1);
            let amount = price * multiplier;
            tx.execute("UPDATE player SET coins = coins + ?1 WHERE id = 1", params![amount])?;
            BoxReward::Coins { amount, multiplier }
        }
    };
    let (coins_delta, ref_id) = match &reward {
        BoxReward::Coins { amount, .. } => (*amount as i64, format!("coins:{amount}")),
        BoxReward::Pack { id, .. } => (0, id.clone()),
        BoxReward::Unlock { key, .. } => (0, key.clone()),
    };
    tx.execute(
        "INSERT INTO ledger (at, action, quantity, coins_delta, ref_type, ref_id) VALUES (?1, 'lootbox_reward', 1, ?2, 'lootbox', ?3)",
        params![at, coins_delta, ref_id],
    )?;
    Ok(reward)
}

/// Earned boxes waiting to be opened.
pub fn boxes_waiting(conn: &Connection) -> u32 {
    conn.query_row("SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'loot_boxes'", [], |r| r.get::<_, i64>(0))
        .map(|n| n.max(0) as u32)
        .unwrap_or(0)
}

/// Give (or, with a negative `n`, take) earned boxes.
pub fn add_boxes(tx: &Transaction, n: i64) -> Result<()> {
    let have = boxes_waiting(tx) as i64;
    tx.execute(
        "INSERT INTO meta (key, value) VALUES ('loot_boxes', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![(have + n).max(0).to_string()],
    )?;
    Ok(())
}

/// Open one earned box, if there is one.
pub fn open_earned_box(tx: &Transaction) -> Result<Option<BoxReward>> {
    if boxes_waiting(tx) == 0 {
        return Ok(None);
    }
    add_boxes(tx, -1)?;
    open_box(tx, 0).map(Some)
}

/// The chance a round earns a box (economy.lootBox.earn): `since` is rounds
/// since the last box, this one included; `great` is a round of 80% or more.
/// Nothing right after a box, rising odds the longer you go without one, and
/// a sure box after `pityRounds`, so it's random but never feels stingy.
pub fn box_chance(since: i64, great: bool) -> f64 {
    let earn = &economy()["lootBox"]["earn"];
    let min_between = num(&earn["minRoundsBetween"], 3.0) as i64;
    let pity = num(&earn["pityRounds"], 14.0) as i64;
    if since < min_between {
        return 0.0;
    }
    if since >= pity {
        return 1.0;
    }
    let base = num(&earn["baseChance"], 0.06);
    let bonus = if great { num(&earn["greatBonus"], 0.10) } else { 0.0 };
    let step = num(&earn["dryStep"], 0.04);
    (base + bonus + step * (since - min_between) as f64).min(1.0)
}

/// The box meter: rounds since the last box, and the round by which one is
/// sure to come (economy.lootBox.earn.pityRounds).
pub fn box_meter(conn: &Connection) -> (i64, i64) {
    let since: i64 = conn
        .query_row("SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'rounds_since_box'", [], |r| r.get(0))
        .unwrap_or(0);
    let pity = num(&economy()["lootBox"]["earn"]["pityRounds"], 22.0) as i64;
    (since.min(pity), pity)
}

/// What finishing a round gave.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct RoundOutcome {
    pub box_earned: bool,
    pub coins: u32,
    /// the round's coins were a lucky ×3
    pub lucky: bool,
}

/// A practice round ended: maybe coins (usually after a great round, 90%+;
/// random amount, sometimes lucky ×3), and maybe a box (see `box_chance`).
pub fn finish_round(tx: &Transaction, great: bool) -> Result<RoundOutcome> {
    let read = |key: &str| -> i64 {
        tx.query_row("SELECT CAST(value AS INTEGER) FROM meta WHERE key = ?1", params![key], |r| r.get(0)).unwrap_or(0)
    };
    let set = |key: &str, v: i64| -> Result<()> {
        tx.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, v.to_string()],
        )?;
        Ok(())
    };
    let done = read("rounds_done") + 1;
    set("rounds_done", done)?;

    // coins for the round: usually after a great round, sometimes otherwise,
    // random amount, now and then lucky ×3
    let rc = &economy()["roundCoins"];
    let tier = &rc[if great { "great" } else { "other" }];
    let (chance, lo, hi) = if great { (0.85, 5.0, 12.0) } else { (0.4, 1.0, 4.0) };
    let (chance, lo, hi) = (num(&tier["chance"], chance), num(&tier["min"], lo) as u64, num(&tier["max"], hi) as u64);
    let roll = |seed: u64| (seed % 1_000_000) as f64 / 1_000_000.0;
    let mut coins = if roll(rarity_seed()) < chance { lo + rarity_seed() % (hi.max(lo) - lo + 1) } else { 0 };
    let lucky = coins > 0 && roll(rarity_seed()) < num(&rc["luckyChance"], 0.1);
    if lucky {
        coins *= num(&rc["luckyMultiplier"], 3.0) as u64;
    }
    if coins > 0 {
        let at: String = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))?;
        tx.execute("UPDATE player SET coins = coins + ?1 WHERE id = 1", params![coins as i64])?;
        tx.execute(
            "INSERT INTO ledger (at, action, coins_delta, ref_type, ref_id) VALUES (?1, 'levelup_reward', ?2, 'round', ?3)",
            params![at, coins as i64, done.to_string()],
        )?;
    }

    // maybe a box
    let since = read("rounds_since_box") + 1;
    let roll = (rarity_seed() % 1_000_000) as f64 / 1_000_000.0;
    // at most a few boxes a day (economy.lootBox.earn.dailyCap)
    let date: String = tx.query_row("SELECT date('now','localtime')", [], |r| r.get(0))?;
    let today_key = format!("boxes_on:{date}");
    let today: i64 = tx
        .query_row("SELECT CAST(value AS INTEGER) FROM meta WHERE key = ?1", params![today_key], |r| r.get(0))
        .unwrap_or(0);
    let cap = num(&economy()["lootBox"]["earn"]["dailyCap"], 2.0) as i64;
    let box_earned = today < cap && roll < box_chance(since, great);
    if box_earned {
        // some drops are Minute boxes (watch time, shop.rs) instead
        let minute_share = num(&economy()["lootBox"]["earn"]["minuteBoxShare"], 0.35);
        if (rarity_seed() % 1000) as f64 / 1000.0 < minute_share {
            crate::shop::add_minute_boxes(tx, 1)?;
        } else {
            add_boxes(tx, 1)?;
        }
        tx.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![today_key, (today + 1).to_string()],
        )?;
        set("rounds_since_box", 0)?;
    } else {
        set("rounds_since_box", since)?;
    }
    Ok(RoundOutcome { box_earned, coins: coins as u32, lucky })
}

/// What an owned look sells back for (75% of its price), or None if it
/// can't be sold: free defaults, phrase packs, things you don't own.
pub fn sell_price(conn: &Connection, key: &str) -> Option<u32> {
    let rule = &economy()["sellBack"];
    let share = num(&rule["share"], 0.75);
    let item = economy()["unlockables"].as_array()?.iter().find(|u| u["id"].as_str() == Some(key))?;
    let category = item["category"].as_str()?;
    let sellable = rule["categories"]
        .as_array()
        .map(|c| c.iter().any(|x| x.as_str() == Some(category)))
        .unwrap_or(matches!(category, "theme" | "aura" | "shelf_style" | "voice"));
    let price = num(&item["price"], 0.0);
    if !sellable || price <= 0.0 || item["owned_by_default"].as_bool() == Some(true) {
        return None;
    }
    let owned: bool = conn
        .query_row("SELECT COUNT(*) > 0 FROM unlockables_owned WHERE unlockable_id = ?1", params![key], |r| r.get(0))
        .unwrap_or(false);
    owned.then(|| (price * share).floor() as u32)
}

/// Sell an owned look back. If it was in use, the free default takes its
/// place. Returns the coins paid back.
pub fn sell_back(tx: &Transaction, key: &str) -> Result<u32> {
    let Some(coins) = sell_price(tx, key) else { return Ok(0) };
    let category = economy()["unlockables"]
        .as_array()
        .and_then(|l| l.iter().find(|u| u["id"].as_str() == Some(key)))
        .and_then(|u| u["category"].as_str())
        .unwrap_or("")
        .to_string();
    let at: String = tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))?;
    tx.execute("DELETE FROM unlockables_owned WHERE unlockable_id = ?1", params![key])?;
    tx.execute("UPDATE player SET coins = coins + ?1 WHERE id = 1", params![coins as i64])?;
    tx.execute(
        "INSERT INTO ledger (at, action, coins_delta, ref_type, ref_id) VALUES (?1, 'sell', ?2, 'unlockable', ?3)",
        params![at, coins as i64, key],
    )?;
    if active(tx, &category) == key {
        set_active(tx, &category, default_look(&category))?;
    }
    Ok(coins)
}

/// The secret packs, for the Market's collection: (Italian name, found).
/// Names of packs not found yet stay hidden on screen.
pub fn secret_collection(conn: &Connection) -> Result<Vec<(String, bool)>> {
    let owned: HashSet<String> = conn
        .prepare("SELECT unlockable_id FROM unlockables_owned")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;
    Ok(PACKS
        .iter()
        .filter(|(id, _)| id.starts_with("secret-"))
        .map(|(id, _)| (pack_name(id), owned.contains(*id)))
        .collect())
}

/// The term for a word in a pack phrase: the one the app has (a helper word
/// first, then the most common), or a new word you're learning.
fn word_term(tx: &Transaction, word: &str, at: &str, new_words: &mut u32) -> Result<String> {
    let found: Option<String> = tx
        .query_row(
            "SELECT id FROM terms WHERE normalized = ?1
             ORDER BY type = 'helper' DESC, COALESCE(frequency_rank, 999999) LIMIT 1",
            params![word],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        return Ok(id);
    }
    let base = format!("word-{}", crate::library::slug(word));
    let mut id = base.clone();
    let mut n = 2;
    while tx.query_row("SELECT 1 FROM terms WHERE id = ?1", params![id], |_| Ok(())).optional()?.is_some() {
        id = format!("{base}-{n}");
        n += 1;
    }
    tx.execute(
        "INSERT INTO terms (id, type, text, normalized, part_of_speech, level_source, created_at)
         VALUES (?1, 'word', ?2, ?2, 'unclassified', 'estimated', ?3)",
        params![id, word, at],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO term_progress (term_id, status, updated_at) VALUES (?1, 'locked', ?2)",
        params![id, at],
    )?;
    *new_words += 1;
    Ok(id)
}

/// Accented letters to plain ones, for phrase look-ups ("è" → "e").
fn plain_letter(c: char) -> char {
    match c {
        'à' | 'á' => 'a',
        'è' | 'é' => 'e',
        'ì' | 'í' => 'i',
        'ò' | 'ó' => 'o',
        'ù' | 'ú' => 'u',
        other => other,
    }
}

/// Things you pick one of to change how the app looks or sounds.
pub const LOOKS: [&str; 4] = ["theme", "aura", "shelf_style", "voice"];

/// Is this a category you pick one of (theme, aura, shelf style, voice)?
pub fn is_look(category: &str) -> bool {
    LOOKS.contains(&category)
}

fn default_look(category: &str) -> &'static str {
    match category {
        "theme" => "theme-default",
        "aura" => "aura-default",
        "shelf_style" => "shelf-default",
        _ => "voice-default",
    }
}

/// The look in use for a category ('theme', 'aura', 'shelf_style', 'voice');
/// the free default if none was chosen.
pub fn active(conn: &Connection, category: &str) -> String {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", params![format!("active_{category}")], |r| r.get(0))
        .unwrap_or_else(|_| default_look(category).to_string())
}

/// One look for Settings: free defaults and the ones you own.
#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    pub category: String,
    pub key: String,
    /// Italian name
    pub name: String,
    pub active: bool,
}

/// Every look you can switch to right now (free defaults and owned ones), in shop order.
pub fn owned_looks(conn: &Connection) -> Result<Vec<Look>> {
    let owned: HashSet<String> = conn
        .prepare("SELECT unlockable_id FROM unlockables_owned")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;
    let in_use: Vec<String> = LOOKS.iter().map(|c| active(conn, c)).collect();
    let mut looks = Vec::new();
    for u in economy()["unlockables"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let (Some(key), Some(category), Some(name)) = (u["id"].as_str(), u["category"].as_str(), u["name"].as_str()) else {
            continue;
        };
        let free = u["owned_by_default"].as_bool() == Some(true) || num(&u["price"], 1.0) == 0.0;
        if is_look(category) && (free || owned.contains(key)) {
            looks.push(Look {
                category: category.to_string(),
                key: key.to_string(),
                name: name.to_string(),
                active: in_use.iter().any(|k| k == key),
            });
        }
    }
    Ok(looks)
}

/// Days in a row you've practised, counting today or yesterday as the latest.
/// Feeds the aura: it only ever glows, a missed day just lets it rest.
pub fn practice_streak(conn: &Connection) -> u32 {
    let days: Vec<i64> = conn
        .prepare(
            "SELECT DISTINCT CAST(julianday(date(at, 'localtime')) AS INTEGER) FROM practice_events
             ORDER BY 1 DESC LIMIT 400",
        )
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .unwrap_or_default();
    let today: i64 = conn
        .query_row("SELECT CAST(julianday(date('now', 'localtime')) AS INTEGER)", [], |r| r.get(0))
        .unwrap_or(0);
    let mut expect = match days.first() {
        Some(d) if *d == today || *d == today - 1 => *d,
        _ => return 0,
    };
    let mut streak = 0;
    for d in days {
        if d == expect {
            streak += 1;
            expect -= 1;
        } else {
            break;
        }
    }
    streak
}

/// Make an owned voice or theme the one in use.
pub fn set_active(tx: &Transaction, category: &str, key: &str) -> Result<()> {
    // a natural voice (Sara, Nicola): start fetching its file now
    if category == "voice" && crate::narrator::is_natural(key) {
        crate::narrator::prepare(key);
    }
    tx.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![format!("active_{category}"), key],
    )?;
    Ok(())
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

#[cfg(test)]
mod loot_tests {
    use super::*;

    #[test]
    fn boxes_are_random_but_earned() {
        // never right after a box, always after a long dry spell
        assert_eq!(box_chance(1, true), 0.0);
        assert_eq!(box_chance(30, false), 1.0);
        // great rounds and dry spells raise the odds
        assert!(box_chance(4, true) > box_chance(4, false));
        assert!(box_chance(8, false) > box_chance(4, false));
    }

    #[test]
    fn weights_pick_fairly_and_skip_empty_outcomes() {
        assert_eq!(pick_weighted(&[45, 0, 20], 0.0), Some(0));
        assert_eq!(pick_weighted(&[45, 0, 20], 0.99), Some(2));
        // the empty middle outcome is never picked
        for i in 0..100 {
            assert_ne!(pick_weighted(&[45, 0, 20], i as f64 / 100.0), Some(1));
        }
        assert_eq!(pick_weighted(&[0, 0, 0], 0.5), None);
    }

    #[test]
    fn every_pack_is_built_in_and_secret_ones_are_marked() {
        assert_eq!(PACKS.iter().filter(|(id, _)| id.starts_with("secret-")).count(), 8);
        for (id, json) in PACKS {
            assert!(!json.trim().is_empty(), "{id}");
        }
    }
}
