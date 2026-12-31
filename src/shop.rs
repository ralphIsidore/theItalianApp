// src/shop.rs
//! Batch 2: living prices, paying for generation, cooldowns, watch time,
//! Minute boxes, selling minutes, betting. Coins only: nothing here touches
//! real money, and coins can only be earned.
//!
//! * Living prices (`quote`): base × time of day × made-up "demand" (a slow
//!   random walk per item, moved every hour) × "you just made one" × luck,
//!   with flash sales (12% of hours, ×0.6 for the first 20 minutes) and a
//!   rare free one (2%). Seeded per hour and item, so a price holds still
//!   while you look. Bases and ranges: economy.json `livingPrices`.
//! * Paying (`charge`): checks the rest timer and your coins, takes them,
//!   logs a 'generation' line in the ledger, starts the rest timer
//!   (8–20 min, random). `refund` gives them back if the work fails.
//! * Watch time: 1 coin a minute at base (it moves like the rest), per
//!   video and per minute; when every minute of a video is unlocked you own
//!   it. Spare minutes live in your Bag (from Minute boxes, packs, prizes)
//!   and can be sold back. 5 free minutes a day.
//! * Betting: the house usually wins. Put coins on your next round: pick
//!   the game yourself and a perfect round pays 1.5×; let the roulette pick
//!   and it pays 4×. 90–99% gives them back, under 90% loses them.
//!   At most 50 coins or a fifth of your balance. (economy.json `betting`)

use std::collections::BTreeSet;
use std::sync::OnceLock;

use dioxus::prelude::*;
use icons::{Clock, Coins, Flame, Gift, Package, Zap};
use rusqlite::{params, Connection, OptionalExtension, Result, Transaction};
use serde_json::Value;

use crate::components::*;
use crate::store;

const ECONOMY_JSON: &str = include_str!("data/economy.json");

fn economy() -> &'static Value {
    static E: OnceLock<Value> = OnceLock::new();
    E.get_or_init(|| serde_json::from_str(ECONOMY_JSON).unwrap_or(Value::Null))
}

fn num(v: &Value, fallback: f64) -> f64 {
    v.as_f64().unwrap_or(fallback)
}

// ---------- small helpers ----------

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// splitmix64 → 0..1, the same for the same seed.
pub fn rand01(seed: u64) -> f64 {
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

fn seed_of(parts: &[&str], n: i64) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for b in p.bytes() {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
        h = (h ^ 0xff).wrapping_mul(0x0100_0000_01b3);
    }
    h ^ (n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

fn meta_get(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| r.get(0)).optional().ok().flatten()
}

fn meta_set(tx: &Transaction, key: &str, value: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn meta_int(conn: &Connection, key: &str) -> i64 {
    meta_get(conn, key).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// The phone's local hour and minute, and today's date.
fn local_clock(conn: &Connection) -> (u32, u32, String) {
    conn.query_row(
        "SELECT CAST(strftime('%H','now','localtime') AS INTEGER), CAST(strftime('%M','now','localtime') AS INTEGER), date('now','localtime')",
        [],
        |r| Ok((r.get::<_, i64>(0)? as u32, r.get::<_, i64>(1)? as u32, r.get(2)?)),
    )
    .unwrap_or((12, 0, String::new()))
}

pub fn coins(conn: &Connection) -> u32 {
    conn.query_row("SELECT coins FROM player WHERE id = 1", [], |r| r.get::<_, i64>(0)).map(|c| c.max(0) as u32).unwrap_or(0)
}

fn stamp(tx: &Transaction) -> Result<String> {
    tx.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))
}

/// Take coins (false if there aren't enough). Logged with `action`.
fn take(tx: &Transaction, amount: u32, action: &str, ref_type: &str, ref_id: &str) -> Result<bool> {
    if amount == 0 {
        return Ok(true);
    }
    if coins(tx) < amount {
        return Ok(false);
    }
    let at = stamp(tx)?;
    tx.execute("UPDATE player SET coins = coins - ?1 WHERE id = 1", params![amount as i64])?;
    tx.execute(
        "INSERT INTO ledger (at, action, coins_delta, ref_type, ref_id) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![at, action, -(amount as i64), ref_type, ref_id],
    )?;
    Ok(true)
}

/// Give coins. Logged with `action`.
fn give(tx: &Transaction, amount: u32, action: &str, ref_type: &str, ref_id: &str) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    let at = stamp(tx)?;
    tx.execute("UPDATE player SET coins = coins + ?1 WHERE id = 1", params![amount as i64])?;
    tx.execute(
        "INSERT INTO ledger (at, action, coins_delta, ref_type, ref_id) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![at, action, amount as i64, ref_type, ref_id],
    )?;
    Ok(())
}

// ---------- living prices ----------

/// Things with a living price.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Item {
    Story,
    SongWriting,
    Whisper,
    /// one minute of watch time
    Minute,
    MinuteBox,
}

impl Item {
    pub fn key(self) -> &'static str {
        match self {
            Item::Story => "story",
            Item::SongWriting => "songWriting",
            Item::Whisper => "whisper",
            Item::Minute => "minute",
            Item::MinuteBox => "minuteBox",
        }
    }
    /// (base, lowest, highest) in coins (a minute is in tenths: 10 = 1 coin)
    fn range(self) -> (f64, f64, f64) {
        let d = match self {
            Item::Story => (40.0, 28.0, 64.0),
            Item::SongWriting => (25.0, 15.0, 40.0),
            Item::Whisper => (30.0, 20.0, 45.0),
            Item::Minute => (10.0, 7.0, 16.0),
            Item::MinuteBox => (12.0, 8.0, 20.0),
        };
        let v = &economy()["livingPrices"][self.key()];
        (num(&v["base"], d.0), num(&v["min"], d.1), num(&v["max"], d.2))
    }
    /// Work that rests afterwards (minutes and boxes don't).
    fn rests(self) -> bool {
        matches!(self, Item::Story | Item::SongWriting | Item::Whisper)
    }
}

/// A price right now, with why.
#[derive(Clone, PartialEq, Debug)]
pub struct Quote {
    /// coins (for Item::Minute: tenths of a coin per minute)
    pub price: u32,
    pub base: u32,
    /// -1 cheaper than last hour, 0 same, 1 dearer
    pub trend: i8,
    /// a flash sale: minutes left
    pub flash: Option<u32>,
    pub free: bool,
    /// "demand" above 1.15 → hot, below 0.9 → quiet
    pub hot: bool,
    pub quiet: bool,
}

/// Evening rush dearer, late night cheaper.
pub fn time_factor(hour: u32) -> f64 {
    match hour {
        18..=21 => 1.2,
        12..=13 => 1.1,
        0..=5 => 0.85,
        _ => 1.0,
    }
}

/// The made-up demand for an item in a given hour: a random walk over the
/// last two days, kept between ×0.8 and ×1.4.
pub fn demand(item: Item, hour: i64) -> f64 {
    let mut d: f64 = 1.0;
    for h in (hour - 48)..=hour {
        d += (rand01(seed_of(&["demand", item.key()], h)) - 0.5) * 0.2;
        d = d.clamp(0.8, 1.4);
    }
    d
}

/// Pure price maths (tested): `hour` is hours since 1970, `local` the
/// phone's hour/minute, `recent` seconds since you last made one.
pub fn price_at(item: Item, hour: i64, local_hour: u32, minute: u32, recent: Option<i64>) -> Quote {
    let (base, lo, hi) = item.range();
    let flash_roll = rand01(seed_of(&["flash", item.key()], hour));
    let in_window = minute < 20;
    let free = in_window && flash_roll < 0.02 && item.rests();
    let flash = in_window && flash_roll < 0.12;
    let surge = recent.map(|s| 1.0 + 0.25 * (1.0 - s as f64 / 3600.0).clamp(0.0, 1.0)).unwrap_or(1.0);
    let luck = 0.95 + rand01(seed_of(&["luck", item.key()], hour)) * 0.1;
    let d = demand(item, hour);
    let raw = base * time_factor(local_hour) * d * surge * luck * if flash { 0.6 } else { 1.0 };
    let low = if flash { lo * 0.6 } else { lo };
    let price = if free { 0.0 } else { raw.round().clamp(low.round(), hi) };
    let before = demand(item, hour - 1);
    Quote {
        price: price as u32,
        base: base as u32,
        trend: if d > before + 0.01 { 1 } else if d < before - 0.01 { -1 } else { 0 },
        flash: flash.then(|| 20u32.saturating_sub(minute)),
        free,
        hot: d > 1.15,
        quiet: d < 0.9,
    }
}

pub fn quote(conn: &Connection, item: Item) -> Quote {
    let now = unix_now();
    let (h, m, _) = local_clock(conn);
    let made = meta_int(conn, &format!("made_at:{}", item.key()));
    let recent = (made > 0).then(|| now - made);
    price_at(item, now / 3600, h, m, recent)
}

/// Seconds the generator still rests, if it does.
pub fn resting(conn: &Connection, item: Item) -> Option<i64> {
    let until = meta_int(conn, &format!("rest_until:{}", item.key()));
    let left = until - unix_now();
    (left > 0).then_some(left)
}

#[derive(Clone, PartialEq, Debug)]
pub enum ChargeError {
    Resting(i64),
    NotEnough { price: u32, have: u32 },
    Failed,
}

/// Pay for a piece of generation (or skip its rest by paying double).
/// Returns what was paid, for a refund if the work fails.
// ---------- the wallet on the bus (events.rs) ----------
//
// Every public function here that moves coins reads the wallet before and
// after, and publishes the difference once the change is saved:
// `CoinsEarned { why }` or `CoinsSpent { what }`. Screens and effects listen
// instead of being called from here.

fn wallet() -> u32 {
    store::read(|c| Ok(coins(c))).unwrap_or(0)
}

/// Publish what happened to the wallet since `before`.
fn announce(before: u32, why: &'static str) {
    let after = wallet();
    if after > before {
        crate::events::emit(crate::events::AppEvent::CoinsEarned { amount: after - before, why });
    } else if before > after {
        crate::events::emit(crate::events::AppEvent::CoinsSpent { amount: before - after, what: why });
    }
}

pub fn charge(item: Item, skip_rest: bool) -> std::result::Result<u32, ChargeError> {
    let before = wallet();
    let r = charge_inner(item, skip_rest);
    announce(before, item.key());
    r
}

fn charge_inner(item: Item, skip_rest: bool) -> std::result::Result<u32, ChargeError> {
    let out = store::write(|tx| {
        let q = quote(tx, item);
        let left = resting(tx, item);
        if left.is_some() && !skip_rest {
            return Ok(Err(ChargeError::Resting(left.unwrap_or(0))));
        }
        let price = if left.is_some() { q.price.max(1) * 2 } else { q.price };
        if !take(tx, price, "generation", item.key(), "")? {
            return Ok(Err(ChargeError::NotEnough { price, have: coins(tx) }));
        }
        let now = unix_now();
        meta_set(tx, &format!("made_at:{}", item.key()), &now.to_string())?;
        if item.rests() {
            let rest = 8 * 60 + (rand01(seed_of(&["rest", item.key()], now)) * 12.0 * 60.0) as i64;
            meta_set(tx, &format!("rest_until:{}", item.key()), &(now + rest).to_string())?;
        }
        Ok(Ok(price))
    });
    out.unwrap_or(Err(ChargeError::Failed))
}

/// The work failed: coins back, and no rest.
pub fn refund(item: Item, paid: u32) {
    let before = wallet();
    refund_inner(item, paid);
    announce(before, "refund");
}

fn refund_inner(item: Item, paid: u32) {
    store::write(|tx| {
        give(tx, paid, "generation", item.key(), "refund")?;
        meta_set(tx, &format!("rest_until:{}", item.key()), "0")
    });
}

pub fn clock_text(secs: i64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

// ---------- paying for generation, on screen ----------

/// A pay-and-go button: shows the living price (flash sale, hot/quiet, up or
/// down), takes the coins, then runs `on_paid(paid)`. While the generator
/// rests: a countdown, ideas for meanwhile, and "skip for double".
#[component]
pub fn PayButton(item: Item, #[props(into)] label: String, tone: Tone, on_paid: EventHandler<u32>, disabled: Option<bool>) -> Element {
    let theme = use_theme();
    let mut tick = use_signal(|| 0u32);
    let mut problem = use_signal(|| None::<String>);
    // the price and the rest timer move: look again every second
    use_hook(move || {
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<()>();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if tx.unbounded_send(()).is_err() {
                break;
            }
        });
        spawn(async move {
            use futures_util::StreamExt;
            while rx.next().await.is_some() {
                let next = tick.peek().wrapping_add(1);
                tick.set(next);
            }
        });
    });
    let _ = tick();
    let (q, rest, have) = store::read(|c| Ok((quote(c, item), resting(c, item), coins(c)))).unwrap_or((
        price_at(item, 0, 12, 30, None),
        None,
        0,
    ));
    let disabled = disabled.unwrap_or(false);
    let arrow = match q.trend {
        1 => "↑",
        -1 => "↓",
        _ => "",
    };
    let price_line = if q.free {
        theme.t("FREE right now").to_string()
    } else {
        format!("{} {arrow}", q.price)
    };
    let badge = if let Some(m) = q.flash {
        Some(theme.t("Flash sale · {m} min left").replace("{m}", &m.to_string()))
    } else if q.hot {
        Some(theme.t("In demand 🔥").to_string())
    } else if q.quiet {
        Some(theme.t("Quiet today").to_string())
    } else {
        None
    };
    let mut pay = move |skip: bool| match charge(item, skip) {
        Ok(paid) => {
            problem.set(None);
            crate::sfx::play(crate::sfx::Cue::Coins);
            on_paid.call(paid);
        }
        Err(ChargeError::NotEnough { price, have }) => {
            problem.set(Some(theme.t("You need {p} coins (you have {h}). Practise to earn more.").replace("{p}", &price.to_string()).replace("{h}", &have.to_string())))
        }
        Err(ChargeError::Resting(_)) => {}
        Err(ChargeError::Failed) => problem.set(Some(theme.t("That didn't work. Try again.").to_string())),
    };

    rsx! {
        div { class: "flex flex-col gap-1.5 w-full",
            if let Some(left) = rest {
                div {
                    class: format!(
                        "rounded-2xl p-3 flex flex-col gap-2 border {} {}",
                        theme.surface(),
                        theme.line(),
                    ),
                    div { class: "flex items-center gap-2 font-semibold",
                        Clock { class: "size-4" }
                        {theme.t("Resting · {t}").replace("{t}", &clock_text(left))}
                    }
                    p { class: format!("text-xs {}", theme.muted()),
                        {theme.t("Meanwhile: watch an episode, play a song or practise a round.")}
                    }
                    Button {
                        label: theme
                            .t("Skip the rest · {p} coins")
                            .replace("{p}", &(q.price.max(1) * 2).to_string()),
                        variant: ButtonVariant::Outline,
                        tone,
                        size: Size::Sm,
                        disabled: disabled || have < q.price.max(1) * 2,
                        onclick: move |_| pay(true),
                    }
                }
            } else {
                Button {
                    label: format!("{label} · {price_line}"),
                    icon: rsx! {
                        Coins { class: "size-4" }
                    },
                    tone,
                    full_width: true,
                    disabled,
                    onclick: move |_| pay(false),
                }
            }
            if let Some(b) = badge {
                span { class: "self-center text-[11px] font-bold px-2 py-0.5 rounded-full bg-amber-500/20 text-amber-300",
                    "{b}"
                }
            }
            if let Some(p) = problem() {
                p { class: "text-xs text-red-400 text-center", "{p}" }
            }
        }
    }
}

// ---------- the Bag: spare minutes and Minute boxes ----------

pub fn bag_minutes(conn: &Connection) -> u32 {
    meta_int(conn, "bag_minutes").max(0) as u32
}

fn add_bag_minutes(tx: &Transaction, n: i64) -> Result<()> {
    let have = meta_int(tx, "bag_minutes");
    meta_set(tx, "bag_minutes", &(have + n).max(0).to_string())
}

pub fn minute_boxes(conn: &Connection) -> u32 {
    meta_int(conn, "minute_boxes").max(0) as u32
}

pub fn add_minute_boxes(tx: &Transaction, n: i64) -> Result<()> {
    let have = meta_int(tx, "minute_boxes");
    meta_set(tx, "minute_boxes", &(have + n).max(0).to_string())
}

pub fn episode_tokens(conn: &Connection) -> u32 {
    meta_int(conn, "episode_tokens").max(0) as u32
}

/// What a Minute box gave.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MinutePrize {
    Minutes(u32),
    /// a whole episode, your choice (jackpot)
    Episode,
}

/// Mostly 3–10 minutes, sometimes 15–30, rarely a whole episode.
pub fn roll_minute_box(r: f64, r2: f64) -> MinutePrize {
    if r < 0.03 {
        MinutePrize::Episode
    } else if r < 0.25 {
        MinutePrize::Minutes(15 + (r2 * 16.0) as u32)
    } else {
        MinutePrize::Minutes(3 + (r2 * 8.0) as u32)
    }
}

pub fn buy_minute_box() -> std::result::Result<(), ChargeError> {
    let before = wallet();
    let r = buy_minute_box_inner();
    announce(before, "minute_box");
    r
}

fn buy_minute_box_inner() -> std::result::Result<(), ChargeError> {
    let out = store::write(|tx| {
        let q = quote(tx, Item::MinuteBox);
        if !take(tx, q.price, "buy", "minute_box", "")? {
            return Ok(Err(ChargeError::NotEnough { price: q.price, have: coins(tx) }));
        }
        add_minute_boxes(tx, 1)?;
        Ok(Ok(()))
    });
    out.unwrap_or(Err(ChargeError::Failed))
}

/// A Minute box earned by playing (from the box drops).
pub fn give_minute_box() {
    store::write(|tx| add_minute_boxes(tx, 1));
}

pub fn open_minute_box() -> Option<MinutePrize> {
    store::write(|tx| {
        if minute_boxes(tx) == 0 {
            return Ok(None);
        }
        add_minute_boxes(tx, -1)?;
        let now = unix_now();
        let prize = roll_minute_box(rand01(seed_of(&["mbox"], now)), rand01(seed_of(&["mbox2"], now)));
        match prize {
            MinutePrize::Minutes(n) => add_bag_minutes(tx, n as i64)?,
            MinutePrize::Episode => {
                let t = meta_int(tx, "episode_tokens");
                meta_set(tx, "episode_tokens", &(t + 1).to_string())?;
            }
        }
        let at = stamp(tx)?;
        tx.execute(
            "INSERT INTO ledger (at, action, quantity, coins_delta, ref_type, note) VALUES (?1, 'lootbox_open', 1, 0, 'minute_box', ?2)",
            params![at, format!("{prize:?}")],
        )?;
        Ok(Some(prize))
    })
    .flatten()
}

/// Straight minute packs: a bit dearer per minute than boxes give.
pub const PACKS: [u32; 3] = [5, 15, 30];

pub fn pack_price(conn: &Connection, minutes: u32) -> u32 {
    let per_min = quote(conn, Item::Minute).price as f64 / 10.0;
    (per_min * minutes as f64 * 1.3).ceil() as u32
}

pub fn buy_pack(minutes: u32) -> std::result::Result<(), ChargeError> {
    let before = wallet();
    let r = buy_pack_inner(minutes);
    announce(before, "minute_pack");
    r
}

fn buy_pack_inner(minutes: u32) -> std::result::Result<(), ChargeError> {
    let out = store::write(|tx| {
        let price = pack_price(tx, minutes);
        if !take(tx, price, "buy", "minute_pack", &minutes.to_string())? {
            return Ok(Err(ChargeError::NotEnough { price, have: coins(tx) }));
        }
        add_bag_minutes(tx, minutes as i64)?;
        Ok(Ok(()))
    });
    out.unwrap_or(Err(ChargeError::Failed))
}

/// Is today a random "75% day" (about 1 in 7)? Then selling pays 75%.
pub fn is_75_day(conn: &Connection) -> bool {
    let (_, _, date) = local_clock(conn);
    rand01(seed_of(&["75day", &date], 0)) < 1.0 / 7.0
}

/// Coins for selling one spare minute back now (50–80% of a minute's price,
/// or 75% on a 75% day), in tenths of a coin.
pub fn minute_buyback_tenths(conn: &Connection) -> u32 {
    let q = quote(conn, Item::Minute);
    let hour = unix_now() / 3600;
    let share = if is_75_day(conn) { 0.75 } else { 0.5 + rand01(seed_of(&["buyback"], hour)) * 0.3 };
    (q.price as f64 * share).round() as u32
}

/// Sell `n` spare minutes. Returns the coins paid.
pub fn sell_minutes(n: u32) -> Option<u32> {
    let before = wallet();
    let r = sell_minutes_inner(n);
    announce(before, "sell");
    r
}

fn sell_minutes_inner(n: u32) -> Option<u32> {
    store::write(|tx| {
        let n = n.min(bag_minutes(tx));
        if n == 0 {
            return Ok(0);
        }
        let coins = (minute_buyback_tenths(tx) * n) / 10;
        add_bag_minutes(tx, -(n as i64))?;
        give(tx, coins, "sell", "minutes", &n.to_string())?;
        Ok(coins)
    })
}

// ---------- watch time per video ----------

const WATCH_TABLES: &str = "
CREATE TABLE IF NOT EXISTS video_unlocks (
  video_id TEXT NOT NULL,
  minute   INTEGER NOT NULL,
  PRIMARY KEY (video_id, minute)
);
CREATE TABLE IF NOT EXISTS video_owned (
  video_id TEXT PRIMARY KEY,
  owned_at TEXT NOT NULL
);
";

pub fn ensure(tx: &Transaction) -> Result<()> {
    tx.execute_batch(WATCH_TABLES)
}

/// Free minutes a day.
pub const FREE_PER_DAY: u32 = 5;

pub fn free_left(conn: &Connection) -> u32 {
    let (_, _, date) = local_clock(conn);
    FREE_PER_DAY.saturating_sub(meta_int(conn, &format!("free_used:{date}")) as u32)
}

pub fn owned(conn: &Connection, video: &str) -> bool {
    conn.query_row("SELECT 1 FROM video_owned WHERE video_id = ?1", params![video], |_| Ok(())).optional().ok().flatten().is_some()
}

pub fn unlocked(conn: &Connection, video: &str) -> BTreeSet<u32> {
    conn.prepare("SELECT minute FROM video_unlocks WHERE video_id = ?1")
        .and_then(|mut q| q.query_map(params![video], |r| Ok(r.get::<_, i64>(0)? as u32))?.collect::<Result<BTreeSet<u32>>>())
        .unwrap_or_default()
}

/// The first `n` locked minutes from `from` on.
pub fn next_locked(have: &BTreeSet<u32>, from: u32, total: u32, n: u32) -> Vec<u32> {
    (from..total).filter(|m| !have.contains(m)).take(n as usize).collect()
}

fn mark(tx: &Transaction, video: &str, minutes: &[u32], total: u32) -> Result<bool> {
    for m in minutes {
        tx.execute("INSERT OR IGNORE INTO video_unlocks (video_id, minute) VALUES (?1, ?2)", params![video, *m as i64])?;
    }
    let count: i64 = tx.query_row("SELECT COUNT(*) FROM video_unlocks WHERE video_id = ?1", params![video], |r| r.get(0))?;
    if total > 0 && count as u32 >= total {
        let at = stamp(tx)?;
        tx.execute("INSERT OR IGNORE INTO video_owned (video_id, owned_at) VALUES (?1, ?2)", params![video, at])?;
        return Ok(true);
    }
    Ok(false)
}

/// How to pay for minutes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PayWith {
    Coins,
    Free,
    Bag,
    /// a whole-episode token from a Minute box jackpot
    Token,
}

/// Unlock up to `n` locked minutes from `from` (all of them if n = total).
/// Returns (minutes unlocked, now owned).
pub fn unlock(video: &str, from: u32, total: u32, n: u32, with: PayWith) -> std::result::Result<(u32, bool), ChargeError> {
    let before = wallet();
    let r = unlock_inner(video, from, total, n, with);
    announce(before, "watch_time");
    r
}

fn unlock_inner(video: &str, from: u32, total: u32, n: u32, with: PayWith) -> std::result::Result<(u32, bool), ChargeError> {
    let out = store::write(|tx| {
        ensure(tx)?;
        let have = unlocked(tx, video);
        let mut wanted = next_locked(&have, from, total, n);
        if wanted.is_empty() {
            return Ok(Ok((0, owned(tx, video))));
        }
        match with {
            PayWith::Coins => {
                let per_min = quote(tx, Item::Minute).price as f64 / 10.0;
                // the whole rest of the episode at once: about 10% off
                let whole = wanted.len() as u32 == total - have.len() as u32 && wanted.len() > 10;
                let price = (per_min * wanted.len() as f64 * if whole { 0.9 } else { 1.0 }).ceil() as u32;
                if !take(tx, price, "buy", "watch_time", video)? {
                    return Ok(Err(ChargeError::NotEnough { price, have: coins(tx) }));
                }
            }
            PayWith::Free => {
                let left = free_left(tx);
                wanted.truncate(left as usize);
                let (_, _, date) = local_clock(tx);
                let used = meta_int(tx, &format!("free_used:{date}"));
                meta_set(tx, &format!("free_used:{date}"), &(used + wanted.len() as i64).to_string())?;
            }
            PayWith::Bag => {
                wanted.truncate(bag_minutes(tx) as usize);
                add_bag_minutes(tx, -(wanted.len() as i64))?;
            }
            PayWith::Token => {
                let t = meta_int(tx, "episode_tokens");
                if t <= 0 {
                    return Ok(Err(ChargeError::Failed));
                }
                meta_set(tx, "episode_tokens", &(t - 1).to_string())?;
                wanted = next_locked(&have, 0, total, total);
            }
        }
        let n = wanted.len() as u32;
        let now_owned = mark(tx, video, &wanted, total)?;
        Ok(Ok((n, now_owned)))
    });
    out.unwrap_or(Err(ChargeError::Failed))
}

/// What a video's watch time looks like now.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct WatchState {
    pub owned: bool,
    pub unlocked: BTreeSet<u32>,
    pub bag: u32,
    pub free_left: u32,
    pub tokens: u32,
    /// tenths of a coin per minute
    pub per_min_tenths: u32,
    pub coins: u32,
}

pub fn watch_state(video: &str) -> WatchState {
    store::write(|tx| {
        ensure(tx)?;
        Ok(WatchState {
            owned: owned(tx, video),
            unlocked: unlocked(tx, video),
            bag: bag_minutes(tx),
            free_left: free_left(tx),
            tokens: episode_tokens(tx),
            per_min_tenths: quote(tx, Item::Minute).price,
            coins: coins(tx),
        })
    })
    .unwrap_or_default()
}

pub fn spare_minutes_auto() -> bool {
    store::read(|c| Ok(meta_get(c, "spare_minutes_ask").as_deref() != Some("1"))).unwrap_or(true)
}

/// The locked-minute panel over a video: pay with free minutes, the Bag, a
/// jackpot token or coins (10 minutes or the whole episode).
#[component]
pub fn WatchGate(video_id: String, minute: u32, total: u32, on_unlocked: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut problem = use_signal(|| None::<String>);
    let st = watch_state(&video_id);
    let locked_left = total.saturating_sub(st.unlocked.len() as u32);
    let ten = locked_left.min(10);
    let per = st.per_min_tenths as f64 / 10.0;
    let ten_price = (per * ten as f64).ceil() as u32;
    let all_price = (per * locked_left as f64 * if locked_left > 10 { 0.9 } else { 1.0 }).ceil() as u32;
    let rate = format!("{:.1}", per);
    let vid = use_signal(|| video_id.clone());
    let mut go = move |n: u32, with: PayWith| match unlock(&vid.peek(), minute, total, n, with) {
        Ok((got, owned_now)) if got > 0 || owned_now => {
            crate::sfx::play(if owned_now { crate::sfx::Cue::Fanfare } else { crate::sfx::Cue::Coins });
            on_unlocked.call(());
        }
        Ok(_) => problem.set(Some(theme.t("Nothing left to unlock there.").to_string())),
        Err(ChargeError::NotEnough { price, have }) => problem.set(Some(
            theme.t("You need {p} coins (you have {h}).").replace("{p}", &price.to_string()).replace("{h}", &have.to_string()),
        )),
        Err(_) => problem.set(Some(theme.t("That didn't work. Try again.").to_string())),
    };
    let rate_line = theme.t("Watch time: {r} coins a minute right now").replace("{r}", &rate);
    let ten_label = theme.t("Next {n} min · {p} coins").replace("{n}", &ten.to_string()).replace("{p}", &ten_price.to_string());
    let all_label = theme.t("Own the whole episode · {p} coins").replace("{p}", &all_price.to_string());
    let free_label = theme.t("Use free minutes ({n} left today)").replace("{n}", &st.free_left.to_string());
    let bag_label = theme.t("Use spare minutes ({n})").replace("{n}", &st.bag.to_string());
    let token_label = theme.t("Use an episode unlock ({n})").replace("{n}", &st.tokens.to_string());

    rsx! {
        div { class: "absolute inset-0 z-10 bg-black/85 flex flex-col items-center justify-center gap-2 p-4 text-white text-center",
            Clock { class: "size-6 text-amber-300" }
            p { class: "font-bold", {theme.t("This part is locked")} }
            p { class: "text-xs opacity-80", "{rate_line}" }
            div { class: "flex flex-col gap-1.5 w-full max-w-xs",
                if st.free_left > 0 {
                    Button {
                        label: free_label,
                        tone: Tone::Green,
                        size: Size::Sm,
                        full_width: true,
                        onclick: move |_| go(ten.max(1), PayWith::Free),
                    }
                }
                if st.bag > 0 {
                    Button {
                        label: bag_label,
                        tone: Tone::Blue,
                        size: Size::Sm,
                        full_width: true,
                        onclick: move |_| go(ten.max(1), PayWith::Bag),
                    }
                }
                if st.tokens > 0 {
                    Button {
                        label: token_label,
                        tone: Tone::Purple,
                        size: Size::Sm,
                        full_width: true,
                        onclick: move |_| go(total, PayWith::Token),
                    }
                }
                Button {
                    label: ten_label,
                    tone: Tone::Gold,
                    size: Size::Sm,
                    full_width: true,
                    onclick: move |_| go(ten.max(1), PayWith::Coins),
                }
                if locked_left > ten {
                    Button {
                        label: all_label,
                        variant: ButtonVariant::Outline,
                        tone: Tone::Gold,
                        size: Size::Sm,
                        full_width: true,
                        onclick: move |_| go(total, PayWith::Coins),
                    }
                }
            }
            if let Some(p) = problem() {
                p { class: "text-xs text-red-300", "{p}" }
            }
        }
    }
}

// ---------- the Market's watch-time corner ----------

/// Minute boxes, minute packs, selling minutes, and today's flags.
#[component]
pub fn MinuteShop() -> Element {
    let theme = use_theme();
    let mut tick = use_signal(|| 0u32);
    let _ = tick();
    let mut note = use_signal(|| None::<String>);
    let mut sell_n = use_signal(|| 5u32);
    let (bag, boxes, tokens, box_q, packs, back, day75, have) = store::read(|c| {
        Ok((
            bag_minutes(c),
            minute_boxes(c),
            episode_tokens(c),
            quote(c, Item::MinuteBox),
            PACKS.map(|m| (m, pack_price(c, m))),
            minute_buyback_tenths(c),
            is_75_day(c),
            coins(c),
        ))
    })
    .unwrap_or((0, 0, 0, price_at(Item::MinuteBox, 0, 12, 30, None), PACKS.map(|m| (m, 0)), 0, false, 0));
    let bag_line = theme.t("Spare minutes: {m} · Minute boxes: {b} · Episode unlocks: {t}")
        .replace("{m}", &bag.to_string())
        .replace("{b}", &boxes.to_string())
        .replace("{t}", &tokens.to_string());
    let box_label = theme.t("Buy a Minute box · {p}").replace("{p}", &box_q.price.to_string());
    let n = sell_n().min(bag).max(if bag > 0 { 1 } else { 0 });
    let sell_pay = (back * n) / 10;
    let sell_label = theme.t("Sell {n} min for {c} coins").replace("{n}", &n.to_string()).replace("{c}", &sell_pay.to_string());

    rsx! {
        div { class: "rounded-3xl p-4 flex flex-col gap-3 border border-amber-400/30 bg-gradient-to-br from-amber-500/15 to-pink-500/10",
            div { class: "flex items-center gap-2",
                Clock { class: "size-5 text-amber-300" }
                span { class: "font-bold flex-1", {theme.t("Watch time")} }
                if day75 {
                    span { class: "text-[11px] font-bold px-2 py-0.5 rounded-full bg-green-500/25 text-green-300",
                        {theme.t("75% sell-back day!")}
                    }
                }
            }
            p { class: format!("text-xs {}", theme.muted()), "{bag_line}" }
            if let Some(m) = box_q.flash {
                span { class: "self-start text-[11px] font-bold px-2 py-0.5 rounded-full bg-amber-500/20 text-amber-300",
                    {theme.t("Flash sale · {m} min left").replace("{m}", &m.to_string())}
                }
            }
            div { class: "grid grid-cols-2 gap-2",
                Button {
                    label: box_label,
                    icon: rsx! {
                        Package { class: "size-4" }
                    },
                    tone: Tone::Gold,
                    size: Size::Sm,
                    disabled: have < box_q.price,
                    onclick: move |_| {
                        match buy_minute_box() {
                            Ok(()) => crate::sfx::play(crate::sfx::Cue::Coins),
                            Err(_) => note.set(Some(theme.t("Not enough coins.").to_string())),
                        }
                        tick.set(tick() + 1);
                    },
                }
                Button {
                    label: theme.t("Open a Minute box"),
                    icon: rsx! {
                        Gift { class: "size-4" }
                    },
                    tone: Tone::Pink,
                    size: Size::Sm,
                    disabled: boxes == 0,
                    onclick: move |_| {
                        let line = match open_minute_box() {
                            Some(MinutePrize::Minutes(m)) => {
                                theme.t("+{m} minutes!").replace("{m}", &m.to_string())
                            }
                            Some(MinutePrize::Episode) => {
                                theme.t("JACKPOT: a whole episode unlock!").to_string()
                            }
                            None => String::new(),
                        };
                        crate::sfx::play(crate::sfx::Cue::Reveal);
                        note.set(Some(line));
                        tick.set(tick() + 1);
                    },
                }
            }
            div { class: "flex flex-wrap gap-2",
                for (m , p) in packs {
                    button {
                        key: "{m}",
                        class: format!("px-3 py-1.5 rounded-xl text-xs font-semibold border {}", theme.line()),
                        disabled: have < p,
                        onclick: move |_| {
                            if buy_pack(m).is_ok() {
                                crate::sfx::play(crate::sfx::Cue::Coins);
                            }
                            tick.set(tick() + 1);
                        },
                        {
                            theme
                                .t("{m} min · {p}")
                                .replace("{m}", &m.to_string())
                                .replace("{p}", &p.to_string())
                        }
                    }
                }
            }
            if bag > 0 {
                div { class: "flex items-center gap-2",
                    input {
                        class: format!("w-16 h-9 rounded-lg border px-2 text-sm bg-transparent {}", theme.line()),
                        r#type: "number",
                        min: "1",
                        value: "{n}",
                        oninput: move |e| sell_n.set(e.value().parse().unwrap_or(1)),
                    }
                    Button {
                        label: sell_label,
                        variant: ButtonVariant::Outline,
                        tone: Tone::Green,
                        size: Size::Sm,
                        onclick: move |_| {
                            if let Some(c) = sell_minutes(n) {
                                note.set(Some(theme.t("+{c} coins").replace("{c}", &c.to_string())));
                                crate::sfx::play(crate::sfx::Cue::Coins);
                            }
                            tick.set(tick() + 1);
                        },
                    }
                }
            }
            if let Some(line) = note() {
                p { class: "text-sm font-bold text-amber-200", "{line}" }
            }
        }
    }
}

// ---------- betting ----------
//
// Two ways to bet on your next round:
// * a plain bet: you pick the game; a perfect round pays 1.5× the stake;
// * roulette: the app spins and picks the game for you; a perfect round
//   pays 4×. That's the one we want you to take.
// Either way 90–99% gives the coins back and anything less loses them: the
// house usually wins. Coins only (never real money), and only coins you earned.

/// How the coins are riding.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BetKind {
    /// you choose the game
    Plain,
    /// the roulette chose it
    Roulette,
}

/// The coins on your next round, if any.
pub fn current_bet(conn: &Connection) -> u32 {
    meta_int(conn, "bet_stake").max(0) as u32
}

pub fn current_bet_kind(conn: &Connection) -> BetKind {
    if meta_get(conn, "bet_kind").as_deref() == Some("roulette") {
        BetKind::Roulette
    } else {
        BetKind::Plain
    }
}

/// The game the roulette picked (its place in the Practice list), while its bet is riding.
pub fn bet_game(conn: &Connection) -> Option<usize> {
    if current_bet(conn) == 0 || current_bet_kind(conn) != BetKind::Roulette {
        return None;
    }
    meta_get(conn, "bet_game").and_then(|g| g.parse().ok())
}

pub fn max_stake(conn: &Connection) -> u32 {
    let cap = num(&economy()["betting"]["maxStake"], 50.0) as u32;
    cap.min(coins(conn) / 5)
}

/// Payout in tenths of the stake: 15 (1.5×) plain, 40 (4×) roulette.
pub fn payout_tenths(kind: BetKind) -> u32 {
    let b = &economy()["betting"];
    let x = match kind {
        BetKind::Plain => num(&b["payout"], 1.5),
        BetKind::Roulette => num(&b["roulettePayout"], 4.0),
    };
    (x * 10.0).round() as u32
}

/// "1.5" or "4": the payout, for the screen.
pub fn payout_text(kind: BetKind) -> String {
    let t = payout_tenths(kind);
    if t % 10 == 0 {
        (t / 10).to_string()
    } else {
        format!("{}.{}", t / 10, t % 10)
    }
}

/// Put `stake` coins on the next round. For roulette, `game` is the one it picked.
pub fn place_bet(stake: u32, kind: BetKind, game: Option<usize>) -> bool {
    let before = wallet();
    let r = place_bet_inner(stake, kind, game);
    announce(before, "bet");
    r
}

fn place_bet_inner(stake: u32, kind: BetKind, game: Option<usize>) -> bool {
    store::write(|tx| {
        if current_bet(tx) > 0 || stake == 0 || stake > max_stake(tx) {
            return Ok(false);
        }
        if !take(tx, stake, "buy", "bet", if kind == BetKind::Roulette { "roulette" } else { "" })? {
            return Ok(false);
        }
        meta_set(tx, "bet_stake", &stake.to_string())?;
        meta_set(tx, "bet_kind", if kind == BetKind::Roulette { "roulette" } else { "plain" })?;
        meta_set(tx, "bet_game", &game.map(|g| g.to_string()).unwrap_or_default())?;
        Ok(true)
    })
    .unwrap_or(false)
}

/// The roulette's pick among `n` games: random each spin.
pub fn spin(n: usize) -> usize {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7);
    ((rand01(nanos) * n as f64) as usize).min(n.saturating_sub(1))
}

/// What a bet came to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BetResult {
    /// a perfect round: the big payout
    Won(u32),
    Returned(u32),
    Lost(u32),
}

/// Pure rule (house usually wins): `win_at`% or more pays the stake times
/// `payout_tenths`/10 (rounded up), `safe_at`% or more gives it back,
/// anything less loses it.
pub fn bet_rule(stake: u32, accuracy: u32, win_at: u32, safe_at: u32, payout_tenths: u32) -> BetResult {
    if accuracy >= win_at {
        BetResult::Won((stake * payout_tenths).div_ceil(10))
    } else if accuracy >= safe_at {
        BetResult::Returned(stake)
    } else {
        BetResult::Lost(stake)
    }
}

/// With economy.json's numbers: perfect pays 1.5× (plain) or 4× (roulette), 90–99% back, else lost.
pub fn bet_outcome(stake: u32, accuracy: u32, kind: BetKind) -> BetResult {
    let b = &economy()["betting"];
    bet_rule(stake, accuracy, num(&b["winAt"], 100.0) as u32, num(&b["safeAt"], 90.0) as u32, payout_tenths(kind))
}

/// The game being played now (its place in the Practice list), set when a
/// game starts. A roulette bet only settles on a round of its own game:
/// other games can be played in between without touching it.
pub static ROUND_GAME: GlobalSignal<Option<usize>> = Signal::global(|| None);

/// A round ended: settle the bet on it (at most once).
pub fn settle_bet(accuracy: u32) -> Option<BetResult> {
    let before = wallet();
    let r = settle_bet_inner(accuracy);
    if let Some(res) = r {
        let (outcome, coins) = match res {
            BetResult::Won(c) => ("won", c),
            BetResult::Returned(c) => ("returned", c),
            BetResult::Lost(_) => ("lost", 0),
        };
        crate::events::emit(crate::events::AppEvent::BetSettled { outcome, coins });
    }
    announce(before, "bet");
    r
}

fn settle_bet_inner(accuracy: u32) -> Option<BetResult> {
    let round_game = *ROUND_GAME.peek();
    store::write(|tx| {
        let stake = current_bet(tx);
        if stake == 0 {
            return Ok(None);
        }
        let kind = current_bet_kind(tx);
        // a roulette bet waits for its own game
        if kind == BetKind::Roulette {
            if let Some(wanted) = bet_game(tx) {
                if round_game != Some(wanted) {
                    return Ok(None);
                }
            }
        }
        meta_set(tx, "bet_stake", "0")?;
        meta_set(tx, "bet_game", "")?;
        let r = bet_outcome(stake, accuracy, kind);
        match r {
            BetResult::Won(c) | BetResult::Returned(c) => give(tx, c, "drop", "bet", &accuracy.to_string())?,
            BetResult::Lost(_) => {}
        }
        Ok(Some(r))
    })
    .flatten()
}

/// "x/y", "x of y" or "x%" in a score line → percent.
pub fn accuracy_of(score: &str) -> Option<u32> {
    let nums: Vec<u32> = score.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    if score.contains('%') {
        return nums.first().copied().map(|p| p.min(100));
    }
    match nums.as_slice() {
        [a, b, ..] if *b > 0 => Some((a * 100 / b).min(100)),
        _ => None,
    }
}

/// On the Practice screen: put coins on your next round, plainly (you pick
/// the game, 1.5×) or on the roulette (it picks, 4×). `game_name` is the
/// roulette's game while its bet rides; `on_roulette` gets the stake and
/// spins; `on_play` starts the roulette's game.
#[component]
pub fn BetCard(game_name: Option<String>, on_roulette: EventHandler<u32>, on_play: EventHandler<()>) -> Element {
    let theme = use_theme();
    let mut tick = use_signal(|| 0u32);
    let _ = tick();
    let (bet, kind, cap) = store::read(|c| Ok((current_bet(c), current_bet_kind(c), max_stake(c)))).unwrap_or((0, BetKind::Plain, 0));
    let mut stake = use_signal(|| 10u32);
    let s = stake().min(cap).max(if cap > 0 { 1 } else { 0 });
    let plain_x = payout_text(BetKind::Plain);
    let spin_x = payout_text(BetKind::Roulette);
    let riding_roulette = bet > 0 && kind == BetKind::Roulette;
    let line = if riding_roulette {
        theme
            .t("{c} coins on a roulette round of {g}. Perfect pays {x}×, 90%+ gives them back.")
            .replace("{c}", &bet.to_string())
            .replace("{g}", game_name.as_deref().unwrap_or("?"))
            .replace("{x}", &spin_x)
    } else if bet > 0 {
        theme.t("{c} coins riding on your next round. Perfect pays {x}×, 90%+ gives them back.").replace("{c}", &bet.to_string()).replace("{x}", &plain_x)
    } else {
        theme
            .t("Bet on your next round. Pick the game yourself and a perfect round pays {p}×. Let the roulette pick and it pays {r}×. 90–99% gives your coins back; anything less loses them.")
            .replace("{p}", &plain_x)
            .replace("{r}", &spin_x)
    };
    let bet_label = theme.t("Bet {c} · {x}×").replace("{c}", &s.to_string()).replace("{x}", &plain_x);
    let spin_label = theme.t("Roulette {c} · {x}×").replace("{c}", &s.to_string()).replace("{x}", &spin_x);
    let play_label = theme.t("Continue previous game: {g}").replace("{g}", game_name.as_deref().unwrap_or(""));
    let waiting_line = theme.t("Your roulette bet is waiting on {g}. Play anything else meanwhile: only a round of {g} settles it.").replace("{g}", game_name.as_deref().unwrap_or(""));
    rsx! {
        div {
            class: format!(
                "rounded-2xl p-3 flex flex-col gap-2 border border-amber-400/30 {}",
                theme.surface(),
            ),
            div { class: "flex items-center gap-2",
                Flame { class: "size-4 text-amber-400" }
                span { class: "font-bold text-sm flex-1", {theme.t("Feeling lucky?")} }
            }
            p { class: format!("text-xs {}", theme.muted()), "{line}" }
            if riding_roulette {
                Button {
                    label: play_label,
                    icon: rsx! {
                        Zap { class: "size-4" }
                    },
                    tone: Tone::Gold,
                    size: Size::Sm,
                    full_width: true,
                    onclick: move |_| on_play.call(()),
                }
                p { class: format!("text-[11px] text-center {}", theme.muted()), "{waiting_line}" }
            }
            if bet == 0 && cap > 0 {
                div { class: "flex flex-wrap items-center gap-2",
                    for v in [5u32, 10, 25, 50] {
                        if v <= cap {
                            button {
                                key: "{v}",
                                class: if s == v { "px-2.5 py-1 rounded-lg text-xs font-bold bg-amber-500 text-black" } else { "px-2.5 py-1 rounded-lg text-xs border border-amber-400/40" },
                                onclick: move |_| stake.set(v),
                                "{v}"
                            }
                        }
                    }
                }
                // stacked, so long labels never push past the card's edge
                div { class: "flex flex-col gap-2",
                    // the one we want you to take: big and gold
                    Button {
                        label: spin_label,
                        icon: rsx! {
                            Flame { class: "size-4" }
                        },
                        tone: Tone::Gold,
                        size: Size::Sm,
                        full_width: true,
                        onclick: move |_| on_roulette.call(s),
                    }
                    Button {
                        label: bet_label,
                        variant: ButtonVariant::Outline,
                        tone: Tone::Gold,
                        size: Size::Sm,
                        full_width: true,
                        onclick: move |_| {
                            if place_bet(s, BetKind::Plain, None) {
                                crate::sfx::play(crate::sfx::Cue::Coins);
                            }
                            tick.set(tick() + 1);
                        },
                    }
                }
            }
        }
    }
}

// ---------- TEMPORARY: test coins (dev_tools.rs) ----------
// Remove with dev_tools.rs before release (REVISIT.md).

/// Hand the wallet some coins for testing: logged in the ledger like any
/// other coins, and announced on the bus (why "test"), so the coin card plays.
pub fn test_give_coins(amount: u32) {
    let before = wallet();
    store::write(|tx| give(tx, amount, "drop", "test", ""));
    announce(before, "test");
}

/// Set the wallet back to zero for testing: the coins are taken back through
/// the ledger.
pub fn test_reset_coins() {
    let before = wallet();
    store::write(|tx| {
        let have = coins(tx);
        if have == 0 {
            return Ok(());
        }
        take(tx, have, "buy", "test", "reset")?;
        Ok(())
    });
    announce(before, "test_reset");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_stay_in_range_and_hold_still() {
        for item in [Item::Story, Item::SongWriting, Item::Whisper, Item::Minute, Item::MinuteBox] {
            let (_, lo, hi) = item.range();
            for h in 0..500 {
                for local in [3, 9, 12, 19] {
                    let q = price_at(item, 400_000 + h, local, 30, None);
                    assert!(q.price as f64 >= lo.round() && q.price as f64 <= hi, "{item:?} {}", q.price);
                    assert_eq!(q, price_at(item, 400_000 + h, local, 30, None));
                }
            }
        }
        let d = demand(Item::Story, 412_345);
        assert!((0.8..=1.4).contains(&d));
    }

    #[test]
    fn flash_sales_and_free_ones_happen_sometimes() {
        let (mut flash, mut free) = (0, 0);
        for h in 0..5000 {
            let q = price_at(Item::Story, 300_000 + h, 10, 5, None);
            if q.flash.is_some() {
                flash += 1;
            }
            if q.free {
                free += 1;
            }
        }
        assert!((400..800).contains(&flash), "{flash}");
        assert!((40..170).contains(&free), "{free}");
    }

    #[test]
    fn making_one_raises_the_price_for_a_while() {
        let calm = price_at(Item::Story, 420_000, 10, 40, None).price;
        let just = price_at(Item::Story, 420_000, 10, 40, Some(60)).price;
        assert!(just >= calm);
    }

    #[test]
    fn minute_boxes_and_bets() {
        assert_eq!(roll_minute_box(0.01, 0.5), MinutePrize::Episode);
        assert!(matches!(roll_minute_box(0.1, 0.99), MinutePrize::Minutes(15..=30)));
        assert!(matches!(roll_minute_box(0.9, 0.0), MinutePrize::Minutes(3..=10)));
        assert_eq!(bet_rule(10, 100, 100, 90, 40), BetResult::Won(40));
        assert_eq!(bet_rule(10, 100, 100, 90, 15), BetResult::Won(15));
        assert_eq!(bet_rule(5, 100, 100, 90, 15), BetResult::Won(8), "rounded up");
        assert_eq!(bet_rule(10, 95, 100, 90, 40), BetResult::Returned(10));
        assert_eq!(bet_rule(10, 89, 100, 90, 40), BetResult::Lost(10));
        assert_eq!(bet_outcome(10, 100, BetKind::Plain), BetResult::Won(15));
        assert_eq!(bet_outcome(10, 100, BetKind::Roulette), BetResult::Won(40));
        assert_eq!((payout_text(BetKind::Plain), payout_text(BetKind::Roulette)), ("1.5".to_string(), "4".to_string()));
        for _ in 0..50 {
            assert!(spin(7) < 7);
        }
        assert_eq!(accuracy_of("9/10"), Some(90));
        assert_eq!(accuracy_of("8 of 10 right"), Some(80));
        assert_eq!(accuracy_of("72%"), Some(72));
        let have: BTreeSet<u32> = [0, 1, 4].into_iter().collect();
        assert_eq!(next_locked(&have, 0, 8, 3), vec![2, 3, 5]);
    }
}