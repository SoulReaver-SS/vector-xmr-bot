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

use std::collections::HashMap;
use std::time::Duration;

use parse::{Coin, Fiat, Query, Unit};
use vector_sdk::VectorBot;

const ABOUT: &str = "XMR & top coin prices and conversions. Type / for commands. \
Prices: Kraken (CoinGecko fallback), fiat via ECB rates. Not financial advice. \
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
        .string("query", "e.g. $300 to xmr · 2.5 xmr in eur · 0.01 btc xmr · $300 to xmr w/ 3 markup", true)
        .run(|ctx| async move {
            let input = ctx.str("query").unwrap_or_default().to_string();
            let text = match parse::parse(&input) {
                Ok(mut q) => {
                    let from_default = apply_default_markup(&mut q, ctx.msg.author()).await;
                    answer(&q, from_default).await.unwrap_or_else(|e| format!("⚠️ {e}"))
                }
                Err(e) => e,
            };
            let _ = ctx.reply(text).await;
        });

    bot.command("xmr", "XMR price, or convert a USD amount to XMR")
        .number("amount", "USD amount (leave blank for the price)", false)
        .run(|ctx| async move {
            let text = match ctx.number("amount") {
                Some(a) if a > 0.0 && a.is_finite() => {
                    let mut q = Query { amount: a, from: Unit::Fiat(Fiat::Usd), to: Unit::XMR, premium_pct: None };
                    let from_default = apply_default_markup(&mut q, ctx.msg.author()).await;
                    answer(&q, from_default).await.unwrap_or_else(|e| format!("⚠️ {e}"))
                }
                Some(_) => "amount must be above 0".to_string(),
                None => price_line().await.unwrap_or_else(|e| format!("⚠️ {e}")),
            };
            let _ = ctx.reply(text).await;
        });

    bot.command("markup", "Set your default markup %, used when a /convert has no +N%")
        .number("percent", "e.g. 3 for +3%, -2 for a markdown, 0 to clear, blank to show", false)
        .run(|ctx| async move {
            let Some(npub) = ctx.msg.author() else {
                let _ = ctx.reply("couldn't tell who you are, try again").await;
                return;
            };
            let text = match ctx.number("percent") {
                None => match prefs::get(&npub).await {
                    Some(p) => format!("your default markup is {p:+}%\n/markup 0 clears it · add +0% to a /convert to skip it once"),
                    None => "no default markup set. /markup 3 sets +3%".to_string(),
                },
                Some(p) if !p.is_finite() || p.abs() >= 100.0 => "markup must be between -99 and 99".to_string(),
                Some(p) if p == 0.0 => match prefs::set(&npub, None).await {
                    Ok(()) => "default markup cleared".to_string(),
                    Err(e) => format!("⚠️ {e}"),
                },
                Some(p) => match prefs::set(&npub, Some(p)).await {
                    Ok(()) => format!("saved: your conversions now show a {p:+}% line too\n/markup 0 clears it · add +0% to a /convert to skip it once"),
                    Err(e) => format!("⚠️ {e}"),
                },
            };
            let _ = ctx.reply(text).await;
        });

    println!("── listening");
    bot.command("help", "What this bot does and its commands").run(|ctx| async move {
        let _ = ctx.reply(HELP).await;
    });

    // Commands are consumed before this. Anything else in a DM gets the intro, so people
    // know it's a command bot and not a chatbot. In Communities ordinary chat is ignored,
    // or the bot would answer every message in the room.
    let listen = bot.on_message(|_bot, msg| async move {
        if msg.is_mine() || msg.is_group {
            return;
        }
        // One intro per chat per minute, so another bot can't ping-pong with it.
        if !intro_due(&msg.chat_id).await {
            return;
        }
        let _ = msg.reply(HELP).await;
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

const HELP: &str = "Hi, I'm a price bot for Monero and other top coins. I'm not an AI chatbot: \
I only understand the commands below, so free text won't start a conversation.

/convert: convert between coins and money
  /convert $300 to xmr  → how much XMR $300 buys
  /convert 2.5 xmr in eur  → 2.5 XMR in euros
  /convert 0.01 btc to xmr  → BTC to XMR
  /convert 1 sol  → price of 1 SOL in USD
  /convert $300 to xmr w/ 3 markup  → also shows the amount after a 3% markup (handy for P2P quotes)

  Short forms work too. These all mean the same:
  /convert 300usd xmr
  /convert 300 usd xmr
  /convert $300 xmr
  /convert 300$ -> xmr
  /convert 300 dollars in xmr

  \"to\" is optional: /convert 2.5xmr eur
  No target: coins go to USD, money goes to XMR: /convert 2.5 xmr · /convert $300
  k = thousand: /convert 1k lira xmr · /convert 50k sats
  Markup, any of these: +3% · +3 · w/ 3 markup · markup 3 · 3% premium
  Markdown (discount): -2% · -2 · w/ 2 markdown · 2% discount · 2% off

  Example reply:
  $300.00 USD = 0.813515 XMR
  with +3%: 0.789821 XMR
  1 XMR = $368.77 · Kraken · just now

/xmr: XMR and BTC price right now
  /xmr 300  → how much XMR $300 buys

/markup: save your own default markup
  /markup 3  → all your conversions also show a +3% line
  /markup -2  → a 2% markdown instead
  /markup  → shows your current markup
  /markup 0  → turns it off

/help: this message

Coins: XMR BTC ETH BNB XRP SOL TRX HYPE ZEC DOGE LTC, sats
Fiat: USD EUR GBP TRY JPY CAD AUD CHF
Symbols work too: $ € £ ₺ ¥ ɱ ₿ Ξ Ł
Prices: Kraken, CoinGecko fallback; fiat via ECB. Not financial advice.

This bot is in alpha. Questions, comments or recommendations? Contact SoulReaver:
npub1nu78yt3grwq7jdp0twz56ral4ez6s2xx9zt96yjz8p89grvmzu5sdwndfa";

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

fn age(d: Duration) -> String {
    match d.as_secs() {
        0..=1 => "just now".to_string(),
        s @ 2..=119 => format!("{s}s ago"),
        s => format!("{}m ago", s / 60),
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
            text.push_str(&format!("\nUSD/{} {} (ECB {})", f.code(), convert::group(*r, 4), fx.date));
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
