//! Price layer: coin prices in USD (Kraken, gaps filled by Pyth if keyed, then CoinGecko) and
//! fiat crosses (live via CoinGecko, ECB reference rates as fallback). Cached so a busy room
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

use crate::parse::{Coin, Fiat};

const CRYPTO_TTL: Duration = Duration::from_secs(60);
/// Serve an older price (clearly aged) if every source is down.
const CRYPTO_STALE_MAX: Duration = Duration::from_secs(15 * 60);
/// Live fiat rates (CoinGecko) are refreshed this often; the ECB fallback is daily anyway.
const FX_TTL: Duration = Duration::from_secs(10 * 60);
const HTTP_TIMEOUT: Duration = Duration::from_secs(8);
const UA: &str = "vector-xmr-bot/0.1";

#[derive(Clone, Debug)]
pub struct Crypto {
    /// USD price per coin.
    pub usd: HashMap<Coin, f64>,
    /// Which source(s) the prices came from, e.g. "Kraken" or "Kraken+CoinGecko".
    pub source: String,
    pub fetched: Instant,
}

#[derive(Clone, Debug)]
pub struct Fx {
    /// Units of each fiat per 1 USD. USD itself is 1.0.
    pub per_usd: HashMap<Fiat, f64>,
    /// `None` for live CoinGecko rates; `Some("2026-12-18")` for the ECB fallback's date.
    pub ecb_date: Option<String>,
    pub fetched: Instant,
}

impl Fx {
    /// Where the rate came from, for the reply: "CoinGecko · 2m ago" or "ECB 2026-12-18".
    pub fn label(&self) -> String {
        match &self.ecb_date {
            Some(date) => format!("ECB {date}"),
            None => {
                let s = self.fetched.elapsed().as_secs();
                let age = if s < 2 { "just now".to_string() } else if s < 120 { format!("{s}s ago") } else { format!("{}m ago", s / 60) };
                format!("CoinGecko · {age}")
            }
        }
    }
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

type Prices = HashMap<Coin, f64>;

/// All coins in one request. Returns whatever Kraken answered for.
async fn from_kraken() -> Result<Prices, String> {
    let pairs: Vec<&str> = Coin::ALL.iter().map(|c| c.kraken().0).collect();
    let v = get_json(&format!("https://api.kraken.com/0/public/Ticker?pair={}", pairs.join(",")), None).await?;
    if let Some(errs) = v["error"].as_array().filter(|e| !e.is_empty()) {
        return Err(format!("kraken: {errs:?}"));
    }
    let result = v["result"].as_object().ok_or("kraken: no result")?;
    Ok(Coin::ALL
        .into_iter()
        .filter_map(|c| {
            let (req, key) = c.kraken();
            let ticker = result.get(key).or_else(|| result.get(req))?;
            num(&ticker["c"][0]).map(|p| (c, p))
        })
        .collect())
}

async fn from_pyth(key: &str, want: &[Coin]) -> Result<Prices, String> {
    let ids: Vec<(Coin, &str)> = want.iter().filter_map(|c| c.pyth_id().map(|id| (*c, id))).collect();
    if ids.is_empty() {
        return Ok(Prices::new());
    }
    let query: Vec<String> = ids.iter().map(|(_, id)| format!("ids%5B%5D={id}")).collect();
    let url = format!("https://pyth.dourolabs.app/hermes/v2/updates/price/latest?{}&parsed=true", query.join("&"));
    let v = get_json(&url, Some(key)).await?;
    let feeds = v["parsed"].as_array().ok_or("pyth: no parsed")?;
    Ok(ids
        .into_iter()
        .filter_map(|(coin, id)| {
            let id = id.trim_start_matches("0x");
            let f = feeds.iter().find(|f| f["id"].as_str().map(|s| s.trim_start_matches("0x")) == Some(id))?;
            let p = num(&f["price"]["price"])?;
            let expo = f["price"]["expo"].as_i64()?;
            Some((coin, p * 10f64.powi(expo as i32)))
        })
        .collect())
}

async fn from_coingecko(want: &[Coin]) -> Result<Prices, String> {
    let ids: Vec<&str> = want.iter().map(|c| c.coingecko_id()).collect();
    let url = format!("https://api.coingecko.com/api/v3/simple/price?ids={}&vs_currencies=usd", ids.join(","));
    let v = get_json(&url, None).await?;
    Ok(want.iter().filter_map(|c| num(&v[c.coingecko_id()]["usd"]).map(|p| (*c, p))).collect())
}

/// USD prices for every coin. Kraken first; coins it didn't answer for are filled from
/// Pyth (if keyed), then CoinGecko.
pub async fn crypto() -> Result<Crypto, String> {
    let mut c = cache().lock().await;
    if let Some(hit) = c.crypto.as_ref().filter(|x| x.fetched.elapsed() < CRYPTO_TTL) {
        return Ok(hit.clone());
    }

    let mut usd = Prices::new();
    let mut sources: Vec<&str> = Vec::new();
    let mut errors = Vec::new();
    let missing = |usd: &Prices| Coin::ALL.into_iter().filter(|c| !usd.contains_key(c)).collect::<Vec<_>>();

    match from_kraken().await {
        Ok(p) if !p.is_empty() => {
            usd.extend(p);
            sources.push("Kraken");
        }
        Ok(_) => errors.push("kraken: empty".to_string()),
        Err(e) => errors.push(e),
    }
    if let Some(key) = std::env::var("PYTH_API_KEY").ok().filter(|k| !k.is_empty()) {
        let want = missing(&usd);
        if want.iter().any(|c| c.pyth_id().is_some()) {
            match from_pyth(&key, &want).await {
                Ok(p) if !p.is_empty() => {
                    usd.extend(p);
                    sources.push("Pyth");
                }
                Ok(_) => {}
                Err(e) => errors.push(e),
            }
        }
    }
    let want = missing(&usd);
    if !want.is_empty() {
        match from_coingecko(&want).await {
            Ok(p) if !p.is_empty() => {
                usd.extend(p);
                sources.push("CoinGecko");
            }
            Ok(_) => errors.push("coingecko: empty".to_string()),
            Err(e) => errors.push(e),
        }
    }
    if !errors.is_empty() {
        eprintln!("price sources: {}", errors.join(" | "));
    }

    if !usd.is_empty() {
        let fresh = Crypto { usd, source: sources.join("+"), fetched: Instant::now() };
        c.crypto = Some(fresh.clone());
        return Ok(fresh);
    }
    match c.crypto.as_ref().filter(|x| x.fetched.elapsed() < CRYPTO_STALE_MAX) {
        Some(stale) => Ok(stale.clone()),
        None => Err("couldn't reach any price source right now, try again in a minute".to_string()),
    }
}

/// Live fiat rates from CoinGecko: the price of USDT in every fiat, divided by its price in
/// USD, so a slight USDT depeg cancels out. All fiats in one request.
async fn fx_from_coingecko() -> Result<HashMap<Fiat, f64>, String> {
    let codes: Vec<String> = Fiat::ALL.iter().map(|f| f.code().to_lowercase()).collect();
    let url = format!("https://api.coingecko.com/api/v3/simple/price?ids=tether&vs_currencies={}", codes.join(","));
    let v = get_json(&url, None).await?;
    let usdt_in_usd = num(&v["tether"]["usd"]).ok_or("coingecko fx: no USD")?;
    let mut per_usd = HashMap::from([(Fiat::Usd, 1.0)]);
    for f in Fiat::ALL.into_iter().filter(|f| *f != Fiat::Usd) {
        if let Some(r) = num(&v["tether"][f.code().to_lowercase().as_str()]) {
            per_usd.insert(f, r / usdt_in_usd);
        }
    }
    if per_usd.len() < 2 {
        return Err("coingecko fx: empty".into());
    }
    Ok(per_usd)
}

/// ECB reference rates via Frankfurter: daily, no weekends. The fallback.
async fn fx_from_ecb() -> Result<(HashMap<Fiat, f64>, String), String> {
    let symbols: Vec<&str> = Fiat::ALL.iter().filter(|f| **f != Fiat::Usd).map(|f| f.code()).collect();
    let url = format!("https://api.frankfurter.dev/v1/latest?base=USD&symbols={}", symbols.join(","));
    let v = get_json(&url, None).await?;
    let mut per_usd = HashMap::from([(Fiat::Usd, 1.0)]);
    for f in Fiat::ALL {
        if let Some(r) = num(&v["rates"][f.code()]) {
            per_usd.insert(f, r);
        }
    }
    Ok((per_usd, v["date"].as_str().unwrap_or("?").to_string()))
}

/// Fiat rates per USD: live from CoinGecko, ECB if that fails, the last table if both fail.
/// Only fetched when a non-USD fiat is asked for.
pub async fn fx() -> Result<Fx, String> {
    let mut c = cache().lock().await;
    if let Some(hit) = c.fx.as_ref().filter(|x| x.fetched.elapsed() < FX_TTL) {
        return Ok(hit.clone());
    }
    let fresh = match fx_from_coingecko().await {
        Ok(per_usd) => Ok(Fx { per_usd, ecb_date: None, fetched: Instant::now() }),
        Err(e) => {
            eprintln!("fiat rates: {e}, using ECB");
            fx_from_ecb().await.map(|(per_usd, date)| Fx { per_usd, ecb_date: Some(date), fetched: Instant::now() })
        }
    };
    match fresh {
        Ok(f) => {
            c.fx = Some(f.clone());
            Ok(f)
        }
        // Fiat moves slowly; an older table beats no answer.
        Err(e) => c.fx.clone().ok_or_else(|| format!("couldn't fetch fiat rates: {e}")),
    }
}
