// src/screens/market/marketScreen.rs
//! The Market tab: what the merchant wants today, your bag, selling, and the shop.
//! All text is English here; the Italian comes from data/strings/it.json.

use dioxus::prelude::*;
use icons::{
    BookMarked, BookOpen, Check, Coins, Flame, Gift, HandCoins, Library, LifeBuoy, Mic, Package, Palette, Pin,
    ScrollText, ShoppingBag, Sparkles, Store, Zap,
};

use super::data::{self, BoxReward, BuyResult, HotItem, InventoryItem, ShopItem, WishItem, KINDS};
use crate::app_data::{use_app_data, AppData};
use crate::components::*;
use crate::store;

/// Put a number into a translated line such as "{n} coins".
fn fill(template: &str, n: u32) -> String {
    template.replace("{n}", &n.to_string())
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "object" => "Objects",
        "scroll" => "Scrolls",
        _ => "Energy",
    }
}

fn kind_tone(kind: &str) -> Tone {
    match kind {
        "object" => Tone::Blue,
        "scroll" => Tone::Purple,
        _ => Tone::Gold,
    }
}

fn kind_icon(kind: &str) -> Element {
    match kind {
        "object" => rsx! {
            Package { class: "size-5" }
        },
        "scroll" => rsx! {
            ScrollText { class: "size-5" }
        },
        _ => rsx! {
            Zap { class: "size-5" }
        },
    }
}

/// Shop sections, in order: (category, heading, tone).
const SHOP_SECTIONS: [(&str, &str, Tone); 9] = [
    ("lootBox", "Loot box", Tone::Coral),
    ("extraGeneration", "Extra generations", Tone::Pink),
    ("lifeline", "Lifelines", Tone::Green),
    ("voice", "Narrator voices", Tone::Blue),
    ("theme", "Themes · Colours", Tone::Purple),
    // glows when you practise days in a row
    ("aura", "Themes · Aura", Tone::Blue),
    ("shelf_style", "Themes · Vault shelves", Tone::Gold),
    ("phrase_pack", "Phrase packs", Tone::Gold),
    ("bonus_chapter", "Bonus chapters", Tone::Coral),
];

fn shop_icon(category: &str) -> Element {
    match category {
        "lootBox" => rsx! {
            Gift { class: "size-5" }
        },
        "extraGeneration" => rsx! {
            Sparkles { class: "size-5" }
        },
        "lifeline" => rsx! {
            LifeBuoy { class: "size-5" }
        },
        "voice" => rsx! {
            Mic { class: "size-5" }
        },
        "theme" => rsx! {
            Palette { class: "size-5" }
        },
        "aura" => rsx! {
            Sparkles { class: "size-5" }
        },
        "shelf_style" => rsx! {
            Library { class: "size-5" }
        },
        "phrase_pack" => rsx! {
            BookOpen { class: "size-5" }
        },
        _ => rsx! {
            BookMarked { class: "size-5" }
        },
    }
}

fn tabs() -> Vec<Tab> {
    vec![
        Tab::new("Bag", || rsx! { ShoppingBag { class: "size-5" } }),
        Tab::new("Sell", || rsx! { HandCoins { class: "size-5" } }),
        Tab::new("Shop", || rsx! { Store { class: "size-5" } }),
    ]
}

/// What only this screen reads. Coins and the bag live in AppData.
#[derive(Clone, Copy)]
struct MarketData {
    hot: Signal<Vec<HotItem>>,
    shop: Signal<Vec<ShopItem>>,
    wishes: Signal<Vec<WishItem>>,
}

impl MarketData {
    fn reload(self, app: AppData) {
        let MarketData { mut hot, mut shop, mut wishes } = self;
        hot.set(store::read(data::hot_today).unwrap_or_default());
        shop.set(store::read(data::shop).unwrap_or_default());
        wishes.set(store::read(data::wishlist).unwrap_or_default());
        app.refresh_after_market();
    }
}

#[component]
pub fn MarketScreen() -> Element {
    let theme = use_theme();
    let app = use_app_data();
    let mut tab = use_signal(|| 0usize);
    let mut flash = use_signal(|| None::<String>);
    let market = MarketData {
        hot: use_signal(Vec::new),
        shop: use_signal(Vec::new),
        wishes: use_signal(Vec::new),
    };

    // first open of the day writes today's prices; then read everything
    use_effect(move || {
        store::write(data::ensure_prices_today);
        market.reload(app);
    });

    let coins = app.player.read().coins;
    let bag = app.inventory.read().clone();
    let hot = market.hot.read().clone();

    // ── actions ──
    let sell = move |(kind, term, n): (String, String, u32)| {
        let earned = store::write(|tx| data::sell(tx, &kind, &term, n)).unwrap_or(0);
        flash.set(Some(fill(theme.t("Sold for {n} coins"), earned)));
        market.reload(app);
    };
    let sell_all = move |kind: Option<String>| {
        let earned = store::write(|tx| data::sell_all(tx, kind.as_deref())).unwrap_or(0);
        flash.set(Some(fill(theme.t("Sold for {n} coins"), earned)));
        market.reload(app);
    };
    let buy = move |key: String| {
        // an earned loot box: open it for free
        if key == OPEN_EARNED_BOX {
            let line = match store::write(data::open_earned_box) {
                Some(Some(reward)) => {
                    crate::loot_reveal::show_reward(&reward);
                    reward_line(&theme, &reward)
                }
                _ => theme.t("No boxes waiting").to_string(),
            };
            flash.set(Some(line));
            refresh_palette();
            app.refresh_after_practice();
            market.reload(app);
            return;
        }
        // selling a look back (75%)
        if let Some(item) = key.strip_prefix("sell:") {
            let paid = store::write(|tx| data::sell_back(tx, item)).unwrap_or(0);
            if paid > 0 {
                // announced on the bus: the coin card listens (events.rs)
                crate::events::emit(crate::events::AppEvent::CoinsEarned { amount: paid, why: "sell" });
                flash.set(Some(theme.t("Sold back for {n} coins").replace("{n}", &paid.to_string())));
            }
            refresh_palette();
            app.refresh_after_practice();
            market.reload(app);
            return;
        }
        let line = match store::write(|tx| data::buy(tx, &key)) {
            Some(BuyResult::Opened(reward)) => {
                crate::loot_reveal::show_reward(&reward);
                reward_line(&theme, &reward)
            }
            Some(BuyResult::Bought) => theme.t("Bought! It's ready to use.").to_string(),
            Some(BuyResult::Activated) => theme.t("Now in use").to_string(),
            Some(BuyResult::NotEnoughCoins) => theme.t("Not enough coins").to_string(),
            Some(BuyResult::AlreadyOwned) => theme.t("Owned").to_string(),
            _ => theme.t("Coming soon").to_string(),
        };
        flash.set(Some(line));
        // a new theme shows at once; new phrases reach the Vault
        refresh_palette();
        app.refresh_after_practice();
        market.reload(app);
    };
    let pin = move |key: String| {
        if store::write(|tx| data::toggle_pin(tx, &key)) == Some(false) {
            flash.set(Some(theme.t("Your wishlist is full").to_string()));
        }
        market.reload(app);
    };

    let hot_subtitle = if hot.is_empty() {
        theme.t("Master words to see what the merchant wants today")
    } else {
        theme.t("Practise these for extra coins")
    };

    rsx! {
        div { class: format!("min-h-full pb-28 {} {}", theme.bg(), theme.text()),
            ScreenHeader {
                title: theme.t("Market"),
                size: Size::Lg,
                trailing: rsx! {
                    Pill {
                        label: "",
                        value: coins.to_string(),
                        icon: rsx! {
                            Coins { class: "size-3.5" }
                        },
                        tone: Tone::Gold,
                    }
                },
            }

            div { class: "px-4 pb-4",
                Card {
                    tone: Tone::Coral,
                    variant: CardVariant::Tinted,
                    icon: rsx! {
                        Flame { class: "size-5" }
                    },
                    kicker: theme.t("Hot today"),
                    subtitle: hot_subtitle,
                    if !hot.is_empty() {
                        div { class: "flex flex-wrap gap-2 mt-3",
                            for h in hot {
                                Pill {
                                    label: h.text.clone(),
                                    value: fill(theme.t("{n} coins"), h.price),
                                    icon: kind_icon(&h.item_kind),
                                    tone: Tone::Coral,
                                }
                            }
                        }
                    }
                }
            }

            // watch time: Minute boxes, minute packs, selling minutes (shop.rs)
            div { class: "px-4 pb-4", crate::shop::MinuteShop {} }

            TopTabs { tabs: tabs(), active: tab }

            div { class: "px-4 pt-4 flex flex-col gap-4",
                {
                    match tab() {
                        0 => rsx! {
                            BagView { items: bag }
                        },
                        1 => rsx! {
                            SellView { items: bag, on_sell: sell, on_sell_all: sell_all }
                        },
                        _ => rsx! {
                            ShopView {
                                items: market.shop.read().clone(),
                                wishes: market.wishes.read().clone(),
                                coins,
                                on_buy: buy,
                                on_pin: pin,
                            }
                        },
                    }
                }
            }

            if let Some(line) = flash() {
                div { class: "fixed inset-x-4 bottom-24 z-40 max-w-lg mx-auto",
                    Card {
                        tone: Tone::Gold,
                        variant: CardVariant::Tinted,
                        size: Size::Sm,
                        icon: rsx! {
                            Check { class: "size-5" }
                        },
                        title: line,
                        on_dismiss: move |_| flash.set(None),
                    }
                }
            }
        }
    }
}

// ─── Bag ───────────────────────────────────────────────────────────────────

#[component]
fn BagView(items: Vec<InventoryItem>) -> Element {
    let theme = use_theme();

    if items.is_empty() {
        return rsx! {
            Card {
                icon: rsx! {
                    ShoppingBag { class: "size-5" }
                },
                title: theme.t("Your bag is empty"),
                subtitle: theme.t("Mastered words drop items when you practise them. Sell them here."),
            }
        };
    }

    let worth: u32 = items.iter().filter_map(|i| i.value).sum();

    rsx! {
        div { class: "flex items-baseline justify-between",
            span { class: format!("text-sm {}", theme.muted()), {theme.t("Worth today")} }
            span { class: format!("text-lg font-bold {}", theme.tone(Tone::Gold).fg),
                {fill(theme.t("{n} coins"), worth)}
            }
        }
        for kind in KINDS {
            KindSection {
                kind: kind.to_string(),
                items: items.clone(),
                selling: false,
            }
        }
    }
}

/// One kind (objects, scrolls or energy): a heading and its stacks.
/// With `selling`, each row has Sell 1 / Sell all buttons.
#[component]
fn KindSection(
    kind: String,
    items: Vec<InventoryItem>,
    selling: bool,
    #[props(default)] on_sell: EventHandler<(String, String, u32)>,
    #[props(default)] on_sell_all: EventHandler<Option<String>>,
) -> Element {
    let theme = use_theme();
    let stacks: Vec<InventoryItem> = items.into_iter().filter(|i| i.item_kind == kind).collect();
    if stacks.is_empty() {
        return rsx! {};
    }
    let tone = kind_tone(&kind);
    let total: u32 = stacks.iter().filter_map(|i| i.value).sum();
    let kind_for_all = kind.clone();

    rsx! {
        section { class: "flex flex-col gap-2",
            div { class: "flex items-center gap-2",
                span { class: theme.tone(tone).fg, {kind_icon(&kind)} }
                h3 { class: "font-bold flex-1", {theme.t(kind_label(&kind))} }
                if selling {
                    Button {
                        label: theme.t("Sell all"),
                        variant: ButtonVariant::Outline,
                        tone,
                        size: Size::Sm,
                        onclick: move |_| on_sell_all.call(Some(kind_for_all.clone())),
                    }
                } else {
                    span { class: format!("text-sm {}", theme.muted()),
                        {fill(theme.t("{n} coins"), total)}
                    }
                }
            }
            for item in stacks {
                ItemRow { item: item.clone(), selling, on_sell }
            }
        }
    }
}

#[component]
fn ItemRow(item: InventoryItem, selling: bool, #[props(default)] on_sell: EventHandler<(String, String, u32)>) -> Element {
    let theme = use_theme();
    let price = item.unit_price.unwrap_or(0);
    let meta = format!("× {} · {}", item.quantity, fill(theme.t("{n} each"), price));
    let (k1, t1) = (item.item_kind.clone(), item.term_id.clone());
    let (k2, t2, all) = (item.item_kind.clone(), item.term_id.clone(), item.quantity);
    let value_icon = if item.is_hot { rsx! {
        Flame { class: "size-3.5" }
    } } else { rsx! {
        Coins { class: "size-3.5" }
    } };
    let value_tone = if item.is_hot { Tone::Coral } else { Tone::Gold };

    rsx! {
        ListRow {
            thumb_icon: kind_icon(&item.item_kind),
            thumb_tone: kind_tone(&item.item_kind),
            title: item.text.clone(),
            meta,
            trailing: rsx! {
                if selling {
                    div { class: "flex items-center gap-2",
                        Button {
                            label: theme.t("Sell 1"),
                            variant: ButtonVariant::Outline,
                            size: Size::Sm,
                            onclick: move |_| on_sell.call((k1.clone(), t1.clone(), 1)),
                        }
                        if all > 1 {
                            Button {
                                label: theme.t("All"),
                                size: Size::Sm,
                                onclick: move |_| on_sell.call((k2.clone(), t2.clone(), all)),
                            }
                        }
                    }
                } else {
                    Pill {
                        label: "",
                        value: fill(theme.t("{n} coins"), item.value.unwrap_or(0)),
                        icon: value_icon,
                        tone: value_tone,
                    }
                }
            },
        }
    }
}

// ─── Sell ──────────────────────────────────────────────────────────────────

#[component]
fn SellView(
    items: Vec<InventoryItem>,
    on_sell: EventHandler<(String, String, u32)>,
    on_sell_all: EventHandler<Option<String>>,
) -> Element {
    let theme = use_theme();
    // selling everything takes two taps
    let mut confirm = use_signal(|| false);

    if items.is_empty() {
        return rsx! {
            Card {
                icon: rsx! {
                    HandCoins { class: "size-5" }
                },
                title: theme.t("Nothing to sell yet"),
                subtitle: theme.t("Mastered words drop items when you practise them. Sell them here."),
            }
        };
    }

    let worth: u32 = items.iter().filter_map(|i| i.value).sum();
    let action = if confirm() { theme.t("Tap again to sell everything") } else { theme.t("Sell everything") };
    let action_tone = if confirm() { Tone::Coral } else { Tone::Gold };

    rsx! {
        Card {
            tone: Tone::Gold,
            variant: CardVariant::Tinted,
            icon: rsx! {
                Coins { class: "size-5" }
            },
            kicker: theme.t("Worth today"),
            title: fill(theme.t("{n} coins"), worth),
            action_label: action,
            action_tone,
            on_action: move |_| {
                if confirm() {
                    confirm.set(false);
                    on_sell_all.call(None);
                } else {
                    confirm.set(true);
                }
            },
        }
        for kind in KINDS {
            KindSection {
                kind: kind.to_string(),
                items: items.clone(),
                selling: true,
                on_sell,
                on_sell_all,
            }
        }
    }
}

// ─── Shop ──────────────────────────────────────────────────────────────────

#[component]
fn ShopView(
    items: Vec<ShopItem>,
    wishes: Vec<WishItem>,
    coins: u32,
    on_buy: EventHandler<String>,
    on_pin: EventHandler<String>,
) -> Element {
    let theme = use_theme();

    rsx! {
        LootBoxPanel { coins, on_buy }

        section { class: "flex flex-col gap-2",
            div { class: "flex items-center gap-2",
                span { class: theme.tone(Tone::Gold).fg,
                    Pin { class: "size-5" }
                }
                h3 { class: "font-bold", {theme.t("Wishlist")} }
            }
            if wishes.is_empty() {
                p { class: format!("text-sm {}", theme.muted()),
                    {theme.t("Pin things in the shop to save up for them.")}
                }
            }
            for wish in wishes {
                WishCard { wish: wish.clone(), coins, on_buy }
            }
        }

        for (category , heading , tone) in SHOP_SECTIONS {
            ShopSection {
                category: category.to_string(),
                heading: heading.to_string(),
                tone,
                items: items.iter().filter(|i| i.category == category).cloned().collect::<Vec<_>>(),
                coins,
                on_buy,
                on_pin,
            }
        }
    }
}

/// The key `on_buy` gets for "open an earned box".
const OPEN_EARNED_BOX: &str = "openEarnedBox";

/// What a loot box gave, as one line for the flash message.
fn reward_line(theme: &Theme, reward: &BoxReward) -> String {
    match reward {
        BoxReward::Coins { amount, multiplier } if *multiplier > 1 => {
            theme.t("×{m}! +{n} coins").replace("{m}", &multiplier.to_string()).replace("{n}", &amount.to_string())
        }
        BoxReward::Coins { amount, .. } => theme.t("+{n} coins: your coins back").replace("{n}", &amount.to_string()),
        BoxReward::Pack { name, .. } => theme.t("Secret pack found: {p}! It's on your Vault shelf.").replace("{p}", name),
        BoxReward::Unlock { name, category, .. } if category == "phrase_pack" => {
            theme.t("Surprise! The {p} pack is yours.").replace("{p}", name)
        }
        BoxReward::Unlock { name, .. } => theme.t("Surprise! {p} is yours. Tap Use to switch.").replace("{p}", name),
    }
}

/// Loot boxes: boxes you've earned, the odds, and the secret packs found so far.
#[component]
fn LootBoxPanel(coins: u32, on_buy: EventHandler<String>) -> Element {
    let theme = use_theme();
    let waiting = store::read(|c| Ok(data::boxes_waiting(c))).unwrap_or(0);
    let (coin_odds, pack_odds, surprise_odds) = store::read(data::box_odds).unwrap_or((45, 35, 20));
    let collection = store::read(data::secret_collection).unwrap_or_default();
    let found = collection.iter().filter(|(_, f)| *f).count();
    let odds = theme
        .t("Odds: coins ×1 to ×10 {c}% · secret pack {p}% · surprise {s}%. Never something you own.")
        .replace("{c}", &coin_odds.to_string())
        .replace("{p}", &pack_odds.to_string())
        .replace("{s}", &surprise_odds.to_string());
    let title = if waiting > 0 {
        theme.t("{n} loot boxes waiting").replace("{n}", &waiting.to_string())
    } else {
        theme.t("Boxes drop at random after practice rounds. Great rounds make them likelier.").to_string()
    };
    let gold = theme.tone(Tone::Gold);
    let coral = theme.tone(Tone::Coral);
    let found_line = theme
        .t("Secret packs · {f} of {t} found")
        .replace("{f}", &found.to_string())
        .replace("{t}", &collection.len().to_string());

    rsx! {
        Card {
            tone: Tone::Coral,
            variant: CardVariant::Tinted,
            icon: rsx! {
                Gift { class: "size-5" }
            },
            title,
            subtitle: odds,
            div { class: "flex flex-col gap-3 mt-3",
                if waiting > 0 {
                    Button {
                        label: theme.t("Open a box"),
                        icon: rsx! {
                            Gift { class: "size-4" }
                        },
                        tone: Tone::Coral,
                        full_width: true,
                        onclick: move |_| on_buy.call(OPEN_EARNED_BOX.to_string()),
                    }
                }
                p { class: "text-sm font-semibold", "{found_line}" }
                // a box for each secret pack: closed with a "?" until a loot box opens it
                div { class: "grid grid-cols-4 gap-2",
                    for (name , is_found) in collection {
                        if is_found {
                            div {
                                class: format!(
                                    "flex flex-col items-center gap-1 rounded-xl border-2 p-2 text-center {} {}",
                                    gold.soft,
                                    gold.border,
                                ),
                                Gift { class: "size-7" }
                                span { class: "text-[11px] font-semibold leading-tight",
                                    "{name}"
                                }
                            }
                        } else {
                            div {
                                class: format!(
                                    "relative flex flex-col items-center justify-center rounded-xl border-2 border-dashed p-2 h-[72px] {} {}",
                                    theme.surface(),
                                    theme.line(),
                                ),
                                Package { class: format!("size-8 {}", theme.muted()) }
                                span { class: format!("absolute top-1 right-1.5 text-xs font-extrabold {}", coral.fg),
                                    "?"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn WishCard(wish: WishItem, coins: u32, on_buy: EventHandler<String>) -> Element {
    let theme = use_theme();
    let item = &wish.item;
    let ready = wish.to_go == 0;
    let name = if item.category == "lootBox" || item.category == "extraGeneration" || item.category == "lifeline" {
        theme.t(&item.name).to_string()
    } else {
        item.name.clone()
    };
    let subtitle = if ready { theme.t("Ready to buy").to_string() } else { fill(theme.t("{n} coins to go"), wish.to_go) };
    let plan = if ready || wish.plan.is_empty() {
        None
    } else {
        let steps: Vec<String> = wish.plan.iter().map(|s| format!("{} × {}", s.quantity, s.text)).collect();
        Some(format!("{} {}", theme.t("Fastest: sell"), steps.join(", ")))
    };
    let progress = if item.price == 0 { 1.0 } else { (coins as f32 / item.price as f32).min(1.0) };
    let key = item.key.clone();
    let card_variant = if ready { CardVariant::Tinted } else { CardVariant::Plain };

    rsx! {
        Card {
            tone: Tone::Gold,
            variant: card_variant,
            icon: shop_icon(&item.category),
            title: name,
            subtitle,
            badge: rsx! {
                Pill {
                    label: "",
                    value: fill(theme.t("{n} coins"), item.price),
                    tone: Tone::Gold,
                    size: Size::Sm,
                }
            },
            div { class: "flex flex-col gap-2 mt-3",
                Progress { value: progress, tone: Tone::Gold }
                if let Some(line) = plan {
                    p { class: format!("text-sm {}", theme.muted()), "{line}" }
                }
                if ready && item.on_sale {
                    Button {
                        label: theme.t("Buy"),
                        icon: rsx! {
                            Coins { class: "size-4" }
                        },
                        full_width: true,
                        onclick: move |_| on_buy.call(key.clone()),
                    }
                }
            }
        }
    }
}

#[component]
fn ShopSection(
    category: String,
    heading: String,
    tone: Tone,
    items: Vec<ShopItem>,
    coins: u32,
    on_buy: EventHandler<String>,
    on_pin: EventHandler<String>,
) -> Element {
    let theme = use_theme();
    if items.is_empty() {
        return rsx! {};
    }

    rsx! {
        section { class: "flex flex-col gap-2",
            div { class: "flex items-center gap-2",
                span { class: theme.tone(tone).fg, {shop_icon(&category)} }
                h3 { class: "font-bold", {theme.t(&heading)} }
            }
            for item in items {
                ShopRow {
                    item: item.clone(),
                    tone,
                    coins,
                    on_buy,
                    on_pin,
                }
            }
        }
    }
}

#[component]
fn ShopRow(item: ShopItem, tone: Tone, coins: u32, on_buy: EventHandler<String>, on_pin: EventHandler<String>) -> Element {
    let theme = use_theme();
    // unlockables have Italian names; the rest are English labels to translate
    let name = if item.category == "lootBox" || item.category == "extraGeneration" || item.category == "lifeline" {
        theme.t(&item.name).to_string()
    } else {
        item.name.clone()
    };
    let meta = if !item.on_sale {
        theme.t("Coming soon").to_string()
    } else if item.active {
        theme.t("In use").to_string()
    } else if item.owned && data::is_look(&item.category) {
        theme.t("Owned · tap Use to switch").to_string()
    } else if item.owned && item.category == "phrase_pack" {
        theme.t("Owned · in your Vault and speaking practice").to_string()
    } else if item.owned {
        theme.t("Owned").to_string()
    } else if coins < item.price {
        fill(theme.t("{n} coins to go"), item.price - coins)
    } else {
        fill(theme.t("{n} coins"), item.price)
    };
    let can_buy = item.on_sale && !item.owned && coins >= item.price;
    let (buy_key, pin_key, use_key) = (item.key.clone(), item.key.clone(), item.key.clone());
    // owned looks can be sold back for 75%: tap Sell, then again to confirm
    let sell_for = crate::store::read(|c| Ok(data::sell_price(c, &item.key))).flatten();
    let mut confirm_sell = use_signal(|| false);
    let sell_key = format!("sell:{}", item.key);
    let sell_label = match sell_for {
        Some(n) if confirm_sell() => theme.t("Sell for {n}?").replace("{n}", &n.to_string()),
        Some(n) => theme.t("Sell · {n}").replace("{n}", &n.to_string()),
        None => String::new(),
    };
    let sell_tone = if confirm_sell() { Tone::Coral } else { Tone::Neutral };
    let switchable = item.owned && !item.active && data::is_look(&item.category);
    let owned_label = if item.active { theme.t("In use") } else { theme.t("Owned") };
    let pin_label = if item.pinned { theme.t("Unpin") } else { theme.t("Pin") };

    rsx! {
        ListRow {
            thumb_icon: shop_icon(&item.category),
            thumb_tone: tone,
            title: name,
            meta,
            disabled: !item.on_sale,
            trailing: rsx! {
                div { class: "flex items-center gap-2",
                    if !item.owned {
                        Button {
                            icon: rsx! {
                                Pin { class: "size-4" }
                            },
                            variant: ButtonVariant::Ghost,
                            tone: Tone::Gold,
                            size: Size::Sm,
                            round: true,
                            active: item.pinned,
                            aria_label: pin_label,
                            onclick: move |_| on_pin.call(pin_key.clone()),
                        }
                    }
                    if sell_for.is_some() {
                        Button {
                            label: sell_label,
                            size: Size::Sm,
                            variant: ButtonVariant::Ghost,
                            tone: sell_tone,
                            onclick: move |_| {
                                if confirm_sell() {
                                    confirm_sell.set(false);
                                    on_buy.call(sell_key.clone());
                                } else {
                                    confirm_sell.set(true);
                                }
                            },
                        }
                    }
                    if switchable {
                        Button {
                            label: theme.t("Use"),
                            size: Size::Sm,
                            variant: ButtonVariant::Outline,
                            onclick: move |_| on_buy.call(use_key.clone()),
                        }
                    } else if item.owned {
                        Pill {
                            label: owned_label,
                            icon: rsx! {
                                Check { class: "size-3.5" }
                            },
                            tone: Tone::Green,
                        }
                    } else {
                        Button {
                            label: item.price.to_string(),
                            icon: rsx! {
                                Coins { class: "size-4" }
                            },
                            size: Size::Sm,
                            disabled: !can_buy,
                            onclick: move |_| on_buy.call(buy_key.clone()),
                        }
                    }
                }
            },
        }
    }
}