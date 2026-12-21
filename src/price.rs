//! Price layer: crypto prices in USD (Kraken → Pyth if keyed → CoinGecko) and
//! fiat crosses (ECB reference rates via Frankfurter). Cached so a busy room
//! costs about one request a minute.
//!
//! Every request goes through the Vector SDK's HTTP client, so it follows the
//! bot's transport: with Tor on, these lookups go over Tor too.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::Mutex;
use vector_sdk::net::build_http_client;

use crate::parse::Fiat;

const CRYPTO_TTL: Duration = Duration::from_secs(60);
/// Serve an older price (clearly aged) if every source is down.
const CRYPTO_STALE_MAX: Duration = Duration::from_secs(15 * 60);
const FX_TTL: Duration = Duration::from_secs(6 * 3600);
const HTTP_TIMEOUT: Duration = Duration::from_secs(8);
const UA: &str = "vector-xmr-bot/0.1";

const PYTH_XMR_USD: &str = "0x46b8cc9347f04391764a0361e0b17c3ba394b001e7c304f7650f6376e37c321d";
const PYTH_BTC_USD: &str = "0xe62df6c8b4a85fe1a67db44dc12de5db330f7ac66b72dc658afedf0f4a415b43";

#[derive(Clone, Debug)]
pub struct Crypto {
    pub xmr_usd: f64,
    pub btc_usd: f64,
    pub source: &'static str,
    pub fetched: Instant,
}

#[derive(Clone, Debug)]
pub struct Fx {
    /// Units of each fiat per 1 USD. USD itself is 1.0.
    pub per_usd: HashMap<Fiat, f64>,
    /// The ECB reference date the rates are from, e.g. "2026-12-18".
    pub date: String,
    pub fetched: Instant,
}

#[derive(Default)]
struct Cache {
    crypto: Option<Crypto>,
    fx: Option<Fx>,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Cache::default()))
}

async fn get_json(url: &str, bearer: Option<&str>) -> Result<Value, String> {
    let client = build_http_client(HTTP_TIMEOUT)?;
    let mut req = client.get(url).header("User-Agent", UA);
    if let Some(token) = bearer {
        req = req.bearer_auth(token);
    }
    req.send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json::<Value>()
        .await
        .map_err(|e| e.to_string())
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
    .filter(|x| x.is_finite() && *x > 0.0)
}

async fn from_kraken() -> Result<(f64, f64), String> {
    let v = get_json("https://api.kraken.com/0/public/Ticker?pair=XMRUSD,XBTUSD", None).await?;
    if let Some(errs) = v["error"].as_array().filter(|e| !e.is_empty()) {
        return Err(format!("kraken: {errs:?}"));
    }
    let result = v["result"].as_object().ok_or("kraken: no result")?;
    // Kraken answers under its internal names (XXMRZUSD, XXBTZUSD); match loosely.
    let last = |asset: &str| {
        result
            .iter()
            .find(|(k, _)| k.contains(asset) && k.ends_with("USD"))
            .and_then(|(_, t)| num(&t["c"][0]))
    };
    Ok((last("XMR").ok_or("kraken: no XMR")?, last("XBT").ok_or("kraken: no BTC")?))
}

async fn from_pyth(key: &str) -> Result<(f64, f64), String> {
    let url = format!(
        "https://pyth.dourolabs.app/hermes/v2/updates/price/latest?ids%5B%5D={PYTH_XMR_USD}&ids%5B%5D={PYTH_BTC_USD}&parsed=true"
    );
    let v = get_json(&url, Some(key)).await?;
    let feeds = v["parsed"].as_array().ok_or("pyth: no parsed")?;
    let price = |id: &str| {
        let id = id.trim_start_matches("0x");
        feeds.iter().find(|f| f["id"].as_str().map(|s| s.trim_start_matches("0x")) == Some(id)).and_then(|f| {
            let p = num(&f["price"]["price"])?;
            let expo = f["price"]["expo"].as_i64()?;
            Some(p * 10f64.powi(expo as i32))
        })
    };
    Ok((price(PYTH_XMR_USD).ok_or("pyth: no XMR")?, price(PYTH_BTC_USD).ok_or("pyth: no BTC")?))
}

async fn from_coingecko() -> Result<(f64, f64), String> {
    let v = get_json("https://api.coingecko.com/api/v3/simple/price?ids=monero,bitcoin&vs_currencies=usd", None).await?;
    Ok((
        num(&v["monero"]["usd"]).ok_or("coingecko: no XMR")?,
        num(&v["bitcoin"]["usd"]).ok_or("coingecko: no BTC")?,
    ))
}

/// Current XMR and BTC prices in USD, from the first source that answers.
pub async fn crypto() -> Result<Crypto, String> {
    let mut c = cache().lock().await;
    if let Some(hit) = c.crypto.as_ref().filter(|x| x.fetched.elapsed() < CRYPTO_TTL) {
        return Ok(hit.clone());
    }

    let mut errors = Vec::new();
    let mut fresh: Option<Crypto> = None;

    match from_kraken().await {
        Ok((xmr_usd, btc_usd)) => fresh = Some(Crypto { xmr_usd, btc_usd, source: "Kraken", fetched: Instant::now() }),
        Err(e) => errors.push(e),
    }
    if fresh.is_none() {
        if let Some(key) = std::env::var("PYTH_API_KEY").ok().filter(|k| !k.is_empty()) {
            match from_pyth(&key).await {
                Ok((xmr_usd, btc_usd)) => fresh = Some(Crypto { xmr_usd, btc_usd, source: "Pyth", fetched: Instant::now() }),
                Err(e) => errors.push(e),
            }
        }
    }
    if fresh.is_none() {
        match from_coingecko().await {
            Ok((xmr_usd, btc_usd)) => fresh = Some(Crypto { xmr_usd, btc_usd, source: "CoinGecko", fetched: Instant::now() }),
            Err(e) => errors.push(e),
        }
    }

    if let Some(f) = fresh {
        c.crypto = Some(f.clone());
        return Ok(f);
    }
    eprintln!("price sources failed: {}", errors.join(" | "));
    match c.crypto.as_ref().filter(|x| x.fetched.elapsed() < CRYPTO_STALE_MAX) {
        Some(stale) => Ok(stale.clone()),
        None => Err("couldn't reach any price source right now, try again in a minute".to_string()),
    }
}

/// Fiat rates per USD (ECB reference, daily). Only fetched when a non-USD fiat is asked for.
pub async fn fx() -> Result<Fx, String> {
    let mut c = cache().lock().await;
    if let Some(hit) = c.fx.as_ref().filter(|x| x.fetched.elapsed() < FX_TTL) {
        return Ok(hit.clone());
    }
    let symbols: Vec<&str> = Fiat::ALL.iter().filter(|f| **f != Fiat::Usd).map(|f| f.code()).collect();
    let url = format!("https://api.frankfurter.dev/v1/latest?base=USD&symbols={}", symbols.join(","));
    match get_json(&url, None).await {
        Ok(v) => {
            let mut per_usd = HashMap::from([(Fiat::Usd, 1.0)]);
            for f in Fiat::ALL {
                if let Some(r) = num(&v["rates"][f.code()]) {
                    per_usd.insert(f, r);
                }
            }
            let fresh = Fx {
                per_usd,
                date: v["date"].as_str().unwrap_or("?").to_string(),
                fetched: Instant::now(),
            };
            c.fx = Some(fresh.clone());
            Ok(fresh)
        }
        // FX moves slowly; an older table beats no answer.
        Err(e) => c.fx.clone().ok_or_else(|| format!("couldn't fetch fiat rates: {e}")),
    }
}
