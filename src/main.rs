//! vector-xmr-bot: XMR (and top coins) price and conversion slash commands for Vector.
//!
//!   /convert $300 to xmr     /convert 2.5 xmr in eur     /convert $300 to xmr w/ 3 markup
//!   /xmr                     /xmr 300
//!   /markup 3                (your default markup, applied when a query has no +N%)
//!
//! Config (env or a .env-style file loaded by systemd):
//!   VECTOR_WHITELIST  comma-separated npubs whose Community invites are auto-accepted
//!   VECTOR_NSEC       optional; without it a persistent identity is created in the data dir
//!   VECTOR_DATA_DIR   where the bot keeps its identity and database
//!   BOT_NAME          display name (default "XMR Rates")
//!   USE_TOR=1         route everything over embedded Tor (needs the `tor` build feature)
//!   PYTH_API_KEY      optional; adds Pyth as a second price source

mod coins;
mod convert;
mod parse;
mod prefs;
mod price;
mod stats;

use std::collections::HashMap;
use std::time::Duration;

use parse::{Coin, Fiat, Query, Unit};
use vector_sdk::{IncomingMessage, PostOptions, VectorBot};

const ABOUT: &str = "XMR & top coin prices and conversions. Type /help to get started. \
Prices: Kraken (CoinGecko fallback), fiat live via CoinGecko (ECB fallback). Not financial advice. \
Doesn't keep your DMs; replies delete themselves after 30 days. Keeps anonymous usage counts to improve the bot. \
Alpha: questions, comments or recommendations? Contact SoulReaver: npub1nu78yt3grwq7jdp0twz56ral4ez6s2xx9zt96yjz8p89grvmzu5sdwndfa";

#[tokio::main]
async fn main() -> vector_sdk::Result<()> {
    let name = std::env::var("BOT_NAME").unwrap_or_else(|_| "XMR Rates".to_string());
    let whitelist: Vec<String> = std::env::var("VECTOR_WHITELIST")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let mut builder = VectorBot::builder();
    if let Some(nsec) = std::env::var("VECTOR_NSEC").ok().filter(|s| !s.is_empty()) {
        builder = builder.nsec(nsec);
    }
    if whitelist.is_empty() {
        eprintln!("── VECTOR_WHITELIST is empty: Community invites will wait for manual acceptance");
    } else {
        builder = builder.whitelist(whitelist.clone());
    }
    if std::env::var("USE_TOR").as_deref() == Ok("1") {
        #[cfg(feature = "tor")]
        {
            builder = builder.tor();
            println!("── routing over Tor (bootstrapping can take a bit)");
        }
        #[cfg(not(feature = "tor"))]
        eprintln!("── USE_TOR=1 ignored: this binary was built without the `tor` feature");
    }

    let bot = builder.build().await?;
    println!("── {name} online as {}", bot.npub());
    println!("── auto-joins invites from {} npub(s)", whitelist.len());

    // Bot-flagged profile so Vector badges it and shows its `/` commands. Deferred until
    // listening has connected the relays.
    {
        let bot = bot.clone();
        let name = name.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(10)).await;
            match bot.update_profile(&name, "", "", ABOUT).await {
                Ok(()) => println!("── profile published"),
                Err(e) => eprintln!("── profile publish failed: {e}"),
            }
        });
    }

    bot.command("convert", "Convert between XMR, BTC, other top coins and fiat")
        .string("query", "e.g. $300 to xmr · .573 xmr · how much usd for .573 xmr · $300 xmr w/ 15 markup", true)
        .run(|ctx| async move {
            let input = ctx.str("query").unwrap_or_default().to_string();
            let text = match parse::parse(&input) {
                Ok(mut q) => {
                    stats::hit("convert", ctx.msg.is_group).await;
                    let from_default = apply_default_markup(&mut q, ctx.msg.author()).await;
                    answer(&q, from_default).await.unwrap_or_else(|e| format!("⚠️ {e}"))
                }
                Err(e) => {
                    stats::hit("convert_error", ctx.msg.is_group).await;
                    e
                }
            };
            respond(&ctx.msg, &text).await;
        });

    bot.command("xmr", "XMR price, or convert a USD amount to XMR")
        .number("amount", "USD amount (leave blank for the price)", false)
        .run(|ctx| async move {
            stats::hit("xmr", ctx.msg.is_group).await;
            let text = match ctx.number("amount") {
                Some(a) if a > 0.0 && a.is_finite() => {
                    let mut q = Query { amount: a, from: Unit::Fiat(Fiat::Usd), to: Unit::XMR, premium_pct: None };
                    let from_default = apply_default_markup(&mut q, ctx.msg.author()).await;
                    answer(&q, from_default).await.unwrap_or_else(|e| format!("⚠️ {e}"))
                }
                Some(_) => "amount must be above 0".to_string(),
                None => price_line().await.unwrap_or_else(|e| format!("⚠️ {e}")),
            };
            respond(&ctx.msg, &text).await;
        });

    bot.command("markup", "Save your default markup %, shown on every conversion")
        .number("percent", "e.g. 3 for +3%, 0 to clear, blank to show", false)
        .run(|ctx| async move {
            stats::hit("markup", ctx.msg.is_group).await;
            let text = default_markup_command(ctx.msg.author(), ctx.number("percent"), false).await;
            respond(&ctx.msg, &text).await;
        });

    bot.command("discount", "Save your default discount %, shown on every conversion")
        .number("percent", "e.g. 2 for a 2% discount, 0 to clear, blank to show", false)
        .run(|ctx| async move {
            stats::hit("discount", ctx.msg.is_group).await;
            let text = default_markup_command(ctx.msg.author(), ctx.number("percent"), true).await;
            respond(&ctx.msg, &text).await;
        });

    bot.command("clear", "Wipe our DM from the bot and remove its replies from your app (DMs only)").run(|ctx| async move {
        stats::hit("clear", ctx.msg.is_group).await;
        if ctx.msg.is_group {
            respond(&ctx.msg, "/clear only works in a DM with me. I can't wipe a Community channel.").await;
            return;
        }
        let channel = ctx.msg.channel();
        let chat_id = ctx.msg.chat_id.clone();
        let core = ctx.bot.core();
        // History lives in the bot's database; only recent messages are also in memory, and
        // the newest may not be flushed to the database yet. Read both, delete each id once.
        let db_chat = vector_sdk::vector_core::db::id_cache::get_chat_id_by_identifier(&chat_id).ok();
        let mut tried: std::collections::HashSet<String> = std::collections::HashSet::new();
        let (mut deleted, mut failed, mut hides) = (0usize, 0usize, 0usize);
        let mut first_err: Option<String> = None;
        for _ in 0..50 {
            let mut ids: Vec<(String, bool)> =
                core.get_messages(&chat_id, 500, 0).await.into_iter().map(|m| (m.id, m.mine)).collect();
            if let Some(db_id) = db_chat {
                match vector_sdk::vector_core::db::events::get_message_views(db_id, 200, 0).await {
                    Ok(rows) => ids.extend(rows.into_iter().map(|m| (m.id, m.mine))),
                    Err(e) => {
                        first_err.get_or_insert(format!("history read: {e}"));
                    }
                }
            }
            ids.retain(|(id, _)| !tried.contains(id));
            if ids.is_empty() {
                break;
            }
            for (id, mine) in ids {
                if !tried.insert(id.clone()) {
                    continue;
                }
                match delete_dm_message(&chat_id, &id, mine).await {
                    Ok(hid) => {
                        deleted += 1;
                        if hid {
                            hides += 1;
                        }
                    }
                    Err(e) => {
                        failed += 1;
                        first_err.get_or_insert(e);
                    }
                }
            }
        }
        eprintln!(
            "── /clear in a DM: {deleted} deleted, {hides} hide requests sent, {failed} failed{}",
            first_err.as_deref().map(|e| format!(" (first error: {e})")).unwrap_or_default()
        );
        let mut note = format!("🧹 Cleared {deleted} messages from my side of our DM, and removed my replies from yours. Your own messages you can delete in Vector.");
        if failed > 0 {
            note.push_str(&format!(" {failed} couldn't be deleted."));
        }
        if let Err(e) = channel.send(&note).await {
            eprintln!("── /clear note failed: {e}");
        }
    });

    bot.command("help", "What this bot does and its commands").run(|ctx| async move {
        stats::hit("help", ctx.msg.is_group).await;
        respond(&ctx.msg, HELP).await;
    });

    tokio::spawn(purge_old_dm_replies());

    println!("── listening");
    // Commands are consumed before this. In a DM, plain text is tried as a conversion first
    // (".573 xmr", "how much usd for .573 xmr"), so no slash is needed; anything else gets the
    // intro, so people know it's a command bot and not a chatbot. In Communities ordinary chat
    // is ignored, or the bot would answer every message in the room.
    let listen = bot.on_message(|_bot, msg| async move {
        if msg.is_mine() || msg.is_group {
            return;
        }
        if let Ok(mut q) = parse::parse(msg.text()) {
            stats::hit("convert_text", false).await;
            let from_default = apply_default_markup(&mut q, msg.author()).await;
            let text = answer(&q, from_default).await.unwrap_or_else(|e| format!("⚠️ {e}"));
            respond(&msg, &text).await;
            return;
        }
        // One intro per chat per minute, so another bot can't ping-pong with it.
        if !intro_due(&msg.chat_id).await {
            return;
        }
        stats::hit("intro", false).await;
        respond(&msg, HELP).await;
    });

    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();

    tokio::select! {
        res = listen => res?,
        _ = tokio::signal::ctrl_c() => println!("── interrupted"),
        _ = term => println!("── terminated"),
    }
    bot.logout().await;
    Ok(())
}

const HELP: &str = r#"Hi, I'm a price bot for Monero and other top coins. I'm **not an AI chatbot**: I only understand the commands below, so free text won't start a conversation.

**/convert**: convert between coins and money
- `/convert $300 to xmr` → how much XMR $300 buys
- `/convert 2.5 xmr in eur` → 2.5 XMR in euros
- `/convert 0.01 btc to xmr` → BTC to XMR
- `/convert sol` → price of 1 SOL in USD (no amount means 1)
- `/convert xmr eur` → price of 1 XMR in euros
- `/convert $300 to xmr w/ 3 markup` → also shows the amount after a 3% markup (handy for P2P quotes)

**Ask it like a question:** `/convert how much usd for .573 xmr` · `/convert how much xmr is $300`

**In a DM you can skip the command:** just send `.573 xmr` or `how much usd for .573 xmr`.

**Short forms work too.** These all mean the same: `300usd xmr` · `300 usd xmr` · `$300 xmr` · `300$ -> xmr` · `300 dollars in xmr`
- "to" is optional: `/convert 2.5xmr eur`
- No target: coins go to USD, money goes to XMR: `/convert 2.5 xmr` · `/convert $300`
- k = thousand: `/convert 1k lira xmr` · `/convert 50k sats`
- Markup: `+3%` · `+3` · `%3` · `w/ 3 markup` · `markup 3` · `3% premium`
- Discount: `-2%` · `-2` · `w/ 2 discount` · `2% off` · `w/ 2 markdown`

Example reply:
```
$300.00 USD = 0.813515 XMR
with +3%: 0.789821 XMR
1 XMR = $368.77 · Kraken · just now
```

**/xmr**: XMR and BTC price right now
- `/xmr 300` → how much XMR $300 buys

**/markup** and **/discount**: save your own default, shown on every conversion
- `/markup 3` → a +3% markup
- `/discount 2` → a 2% discount instead
- `/markup` → shows your current setting
- `/markup 0` → turns it off

**/clear**: wipes our DM from the bot and removes the bot's replies from your Vector app (DMs only). Your own messages stay on your side, since only you can delete those: do it in Vector.

**/help**: this message

**Coins:** XMR BTC ETH BNB XRP SOL TRX HYPE ZEC DOGE LTC, sats
**Fiat:** USD EUR GBP TRY JPY CAD AUD CHF
**Symbols:** $ € £ ₺ ¥ ɱ ₿ Ξ Ł
Prices: Kraken, CoinGecko fallback; fiat live via CoinGecko, ECB fallback. Not financial advice.

**Privacy:** I don't keep what you DM me: your message is deleted from my side right after I reply, and my replies delete themselves after 30 days (on both sides, in Vector). To improve the bot I keep anonymous usage counts: which command ran, per day, DM or Community, with no npubs, messages or amounts. If you save a default with /markup or /discount, your npub is stored with that one setting so it can apply to you; `/markup 0` deletes it.

This bot is in **alpha**. Questions, comments or recommendations? Contact SoulReaver:
npub1nu78yt3grwq7jdp0twz56ral4ez6s2xx9zt96yjz8p89grvmzu5sdwndfa"#;

async fn intro_due(chat_id: &str) -> bool {
    static LAST: std::sync::OnceLock<tokio::sync::Mutex<HashMap<String, std::time::Instant>>> =
        std::sync::OnceLock::new();
    let mut last = LAST.get_or_init(|| tokio::sync::Mutex::new(HashMap::new())).lock().await;
    let now = std::time::Instant::now();
    match last.get(chat_id) {
        Some(t) if now.duration_since(*t) < Duration::from_secs(60) => false,
        _ => {
            last.insert(chat_id.to_string(), now);
            true
        }
    }
}

/// Vector's DM hide request, built exactly as vector-core does (deletion.rs,
/// publish_cooperative_hide): a kind-5 rumor naming the message, `k` = 14, expiring in
/// 30 days, gift-wrapped to the DM counterpart. Their Vector app drops the message.
async fn send_hide(recipient_npub: &str, rumor_hex: &str) -> Result<(), String> {
    use nostr_sdk::prelude::*;
    use vector_sdk::vector_core::event_ext::FinalizeUnsignedWithId;

    let client = vector_sdk::vector_core::state::nostr_client().ok_or("not logged in")?;
    let me = vector_sdk::vector_core::state::my_public_key().ok_or("no public key")?;
    let recipient = PublicKey::from_bech32(recipient_npub).map_err(|e| e.to_string())?;
    let target = EventId::from_hex(rumor_hex).map_err(|e| e.to_string())?;
    let expires = Timestamp::from(Timestamp::now().as_secs() + 60 * 60 * 24 * 30);
    let rumor = EventBuilder::new(Kind::EventDeletion, "")
        .tag(Tag::event(target))
        .tag(Tag::custom("k", ["14"]))
        .tag(Tag::expiration(expires))
        .finalize_unsigned_with_id(me);
    vector_sdk::vector_core::inbox_relays::send_gift_wrap(&client, &recipient, rumor, [Tag::expiration(expires)])
        .await
        .map(|_| ())
}

/// How long the bot's replies live. Communities: a NIP-40 expiry on the message itself.
/// DMs have no per-message expiry, so `purge_old_dm_replies` deletes them on schedule.
const REPLY_TTL_SECS: u64 = 30 * 24 * 3600;

/// Reply to `msg` as a threaded reply. In a Community it carries the 30-day expiry; in a DM
/// the bot then forgets the incoming message: its own copy is deleted (the sender's app keeps
/// theirs), so it doesn't keep what people send it.
async fn respond(msg: &IncomingMessage, text: &str) {
    let channel = msg.channel();
    let id = msg.message.id.clone();
    let sent = if msg.is_group {
        let opts = PostOptions::default().reply_to(id.clone()).expires_in(REPLY_TTL_SECS);
        match channel.post(text, opts).await {
            Ok(_) => Ok(()),
            // Older Communities have no per-message expiry either: reply w/o it.
            Err(_) => channel.reply(&id, text).await.map(|_| ()),
        }
    } else {
        channel.reply(&id, text).await.map(|_| ())
    };
    if let Err(e) = sent {
        eprintln!("── reply failed: {e}");
    }
    if !msg.is_group {
        if let Err(e) = vector_sdk::VectorCore.delete_dm(&id).await {
            eprintln!("── couldn't forget an incoming DM: {e}");
        }
    }
}

/// Delete one DM message from the bot's side. For the bot's own messages, make sure the
/// other side's app gets the hide request too. Returns whether a hide request went out.
async fn delete_dm_message(chat_npub: &str, id: &str, mine: bool) -> Result<bool, String> {
    let outcome = vector_sdk::VectorCore.delete_dm(id).await.map_err(|e| e.to_string())?;
    if outcome.cooperative_hide_sent {
        return Ok(true);
    }
    if mine {
        // Vector only sends the hide request when it still knows the recipient, which it
        // forgets for older messages. We know it: the DM's npub. Send the same request.
        send_hide(chat_npub, id).await.map_err(|e| format!("hide: {e}"))?;
        return Ok(true);
    }
    Ok(false)
}

/// Every 6 hours: delete the bot's DM replies older than 30 days, on both sides.
/// Incoming DMs are already forgotten right after the reply, so this is all that's left.
async fn purge_old_dm_replies() {
    loop {
        let cutoff = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
            .saturating_sub(REPLY_TTL_SECS);
        let (mut purged, mut failed) = (0usize, 0usize);
        let chats = vector_sdk::vector_core::db::chats::get_all_chats().unwrap_or_default();
        for chat in chats.into_iter().filter(|c| c.id.starts_with("npub1")) {
            let Ok(db_id) = vector_sdk::vector_core::db::id_cache::get_chat_id_by_identifier(&chat.id) else { continue };
            let mut offset = 0;
            loop {
                let Ok(page) = vector_sdk::vector_core::db::events::get_message_views(db_id, 200, offset).await else { break };
                if page.is_empty() {
                    break;
                }
                let mut kept = 0;
                for m in &page {
                    // `at` is milliseconds in Vector; accept seconds too.
                    let at_secs = if m.at > 10_000_000_000 { m.at / 1000 } else { m.at };
                    if at_secs < cutoff {
                        match delete_dm_message(&chat.id, &m.id, m.mine).await {
                            Ok(_) => purged += 1,
                            Err(_) => {
                                failed += 1;
                                kept += 1;
                            }
                        }
                    } else {
                        kept += 1;
                    }
                }
                // Deleted rows drop out of the table; skip past the ones still there.
                offset += kept;
            }
        }
        if purged > 0 || failed > 0 {
            eprintln!("── purged {purged} DM messages older than 30 days ({failed} failed)");
        }
        tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
    }
}

fn age(d: Duration) -> String {
    match d.as_secs() {
        0..=1 => "just now".to_string(),
        s @ 2..=119 => format!("{s}s ago"),
        s => format!("{}m ago", s / 60),
    }
}

/// `/markup` and `/discount` share one saved value per person: a markup is positive, a
/// discount negative. `/discount 2` saves -2; `/markup -2` does the same.
async fn default_markup_command(author: Option<String>, input: Option<f64>, discount: bool) -> String {
    let Some(npub) = author else {
        return "couldn't tell who you are, try again".to_string();
    };
    let describe = |p: f64| if p < 0.0 { format!("a {}% discount", -p) } else { format!("a +{p}% markup") };
    match input {
        None => match prefs::get(&npub).await {
            Some(p) => format!("your default is {}\n/markup 0 clears it · add +0% to a /convert to skip it once", describe(p)),
            None => "no default set. /markup 3 saves a +3% markup, /discount 2 a 2% discount".to_string(),
        },
        Some(p) if !p.is_finite() || p.abs() >= 100.0 => "must be between 0 and 99".to_string(),
        Some(p) if p == 0.0 => match prefs::set(&npub, None).await {
            Ok(()) => "default cleared".to_string(),
            Err(e) => format!("⚠️ {e}"),
        },
        Some(p) => {
            let value = if discount { -p.abs() } else { p };
            match prefs::set(&npub, Some(value)).await {
                Ok(()) => format!(
                    "saved: your conversions now also show {}\n/markup 0 clears it · add +0% to a /convert to skip it once",
                    describe(value)
                ),
                Err(e) => format!("⚠️ {e}"),
            }
        }
    }
}

/// Fill in the sender's saved markup when the query didn't give one. `+0%` counts as given,
/// so it skips the default for that one query. Returns whether the default was used.
async fn apply_default_markup(q: &mut Query, author: Option<String>) -> bool {
    if q.premium_pct.is_some() {
        return false;
    }
    let Some(npub) = author else { return false };
    match prefs::get(&npub).await {
        Some(p) => {
            q.premium_pct = Some(p);
            true
        }
        None => false,
    }
}

async fn answer(q: &Query, default_markup: bool) -> Result<String, String> {
    let crypto = price::crypto().await?;
    let non_usd_fiat = [q.from, q.to].into_iter().find_map(|u| match u {
        Unit::Fiat(f) if f != Fiat::Usd => Some(f),
        _ => None,
    });

    let usd_only = HashMap::from([(Fiat::Usd, 1.0)]);
    let fx = match non_usd_fiat {
        Some(_) => Some(price::fx().await?),
        None => None,
    };
    let fiat_per_usd = fx.as_ref().map(|f| &f.per_usd).unwrap_or(&usd_only);

    let rates = convert::Rates { coin_usd: &crypto.usd, fiat_per_usd };
    let out = convert::compute(q, &rates)?;

    let mut text = format!("{} = {}", convert::amount(q.amount, q.from), convert::amount(out.market, q.to));
    if let (Some(p), Some(v)) = (q.premium_pct, out.with_premium) {
        if p != 0.0 {
            let note = if default_markup { " (your default)" } else { "" };
            text.push_str(&format!("\nwith {p:+}%{note}: {}", convert::amount(v, q.to)));
        }
    }

    // Rate line for every coin in the pair (XMR first), in USD.
    let mut coins: Vec<Coin> = [q.from, q.to]
        .into_iter()
        .filter_map(|u| match u {
            Unit::Coin(c) => Some(c),
            Unit::Sats => Some(Coin::Btc),
            Unit::Fiat(_) => None,
        })
        .collect();
    coins.sort_by_key(|c| *c != Coin::Xmr);
    coins.dedup();
    let rate_parts: Vec<String> = coins
        .iter()
        .filter_map(|c| crypto.usd.get(c).map(|p| format!("1 {} = ${}", c.code(), usd_price(*p))))
        .collect();
    text.push_str(&format!("\n{} · {} · {}", rate_parts.join(" · "), crypto.source, age(crypto.fetched.elapsed())));
    if let (Some(f), Some(fx)) = (non_usd_fiat, fx.as_ref()) {
        if let Some(r) = fx.per_usd.get(&f) {
            text.push_str(&format!("\nUSD/{} {} · {}", f.code(), convert::group(*r, 4), fx.label()));
        }
    }
    Ok(text)
}

/// USD price with enough decimals for cheap coins: $368.76, $0.7654, $0.04806.
fn usd_price(p: f64) -> String {
    let decimals = if p >= 1.0 { 2 } else if p >= 0.01 { 4 } else { 6 };
    convert::group(p, decimals)
}

async fn price_line() -> Result<String, String> {
    let c = price::crypto().await?;
    Ok(format!(
        "1 XMR = ${} · 1 BTC = ${}\n{} · {}",
        c.usd.get(&Coin::Xmr).map(|p| usd_price(*p)).unwrap_or_else(|| "?".into()),
        c.usd.get(&Coin::Btc).map(|p| convert::group(*p, 0)).unwrap_or_else(|| "?".into()),
        c.source,
        age(c.fetched.elapsed())
    ))
}
