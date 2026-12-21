//! Conversion math and reply formatting. Pure: takes prices in, gives text out.

use std::collections::HashMap;

use crate::parse::{Fiat, Query, Unit};

pub struct Rates<'a> {
    pub xmr_usd: f64,
    pub btc_usd: f64,
    /// Units of each fiat per 1 USD (USD = 1.0). Only needs the fiats in the query.
    pub fiat_per_usd: &'a HashMap<Fiat, f64>,
}

impl Rates<'_> {
    fn usd_value_of_one(&self, unit: Unit) -> Result<f64, String> {
        Ok(match unit {
            Unit::Xmr => self.xmr_usd,
            Unit::Btc => self.btc_usd,
            Unit::Sats => self.btc_usd / 1e8,
            Unit::Fiat(f) => {
                let per_usd = self.fiat_per_usd.get(&f).copied().ok_or_else(|| format!("no rate for {}", f.code()))?;
                1.0 / per_usd
            }
        })
    }
}

pub struct Outcome {
    pub market: f64,
    /// Result after the premium, when one was given.
    pub with_premium: Option<f64>,
}

/// The premium marks up XMR's price (or BTC's when XMR isn't in the pair):
/// buying it gets you less, selling it gets you more.
pub fn compute(q: &Query, r: &Rates) -> Result<Outcome, String> {
    let market = q.amount * r.usd_value_of_one(q.from)? / r.usd_value_of_one(q.to)?;
    let with_premium = q.premium_pct.map(|p| {
        let factor = 1.0 + p / 100.0;
        let priced_is_target = match (q.from, q.to) {
            (_, Unit::Xmr) => true,
            (Unit::Xmr, _) => false,
            (_, Unit::Btc | Unit::Sats) => true,
            _ => false,
        };
        if priced_is_target { market / factor } else { market * factor }
    });
    Ok(Outcome { market, with_premium })
}

/// Thousands-separated with a fixed number of decimals: 1234567.891 → "1,234,567.89".
pub fn group(v: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, v.abs());
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        None => (s.clone(), None),
    };
    let mut out = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(&f);
    }
    if v < 0.0 { format!("-{out}") } else { out }
}

pub fn amount(v: f64, unit: Unit) -> String {
    match unit {
        Unit::Xmr => format!("{} XMR", trim(&group(v, 6), 4)),
        Unit::Btc => format!("{} BTC", trim(&group(v, 8), 2)),
        Unit::Sats => format!("{} sats", group(v.round(), 0)),
        Unit::Fiat(Fiat::Jpy) => format!("¥{}", group(v, 0)),
        Unit::Fiat(f) => format!("{}{} {}", f.symbol(), group(v, 2), f.code()),
    }
}

/// Drop trailing zeros but keep at least `min` decimals: "0.810000" → "0.8100".
fn trim(s: &str, min: usize) -> String {
    let Some((int, frac)) = s.split_once('.') else { return s.to_string() };
    let mut f = frac.trim_end_matches('0').to_string();
    while f.len() < min {
        f.push('0');
    }
    format!("{int}.{f}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn rates(fx: &HashMap<Fiat, f64>) -> Rates<'_> {
        Rates { xmr_usd: 400.0, btc_usd: 100_000.0, fiat_per_usd: fx }
    }

    fn fx() -> HashMap<Fiat, f64> {
        HashMap::from([(Fiat::Usd, 1.0), (Fiat::Try, 50.0), (Fiat::Eur, 0.9)])
    }

    #[test]
    fn math() {
        let fx = fx();
        let r = rates(&fx);
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9 * b.abs().max(1.0);
        assert!(close(compute(&parse("$300 xmr").unwrap(), &r).unwrap().market, 0.75));
        assert!(close(compute(&parse("2 xmr").unwrap(), &r).unwrap().market, 800.0));
        assert!(close(compute(&parse("1 btc xmr").unwrap(), &r).unwrap().market, 250.0));
        assert!(close(compute(&parse("20k lira xmr").unwrap(), &r).unwrap().market, 1.0));
        assert!(close(compute(&parse("1 xmr in eur").unwrap(), &r).unwrap().market, 360.0));
        assert!(close(compute(&parse("100k sats").unwrap(), &r).unwrap().market, 100.0));
        assert!(close(compute(&parse("1 btc to sats").unwrap(), &r).unwrap().market, 1e8));
    }

    #[test]
    fn premium_direction() {
        let fx = fx();
        let r = rates(&fx);
        // Buying XMR with a markup: you get less.
        let buy = compute(&parse("$400 xmr +5%").unwrap(), &r).unwrap();
        assert!(buy.with_premium.unwrap() < buy.market);
        // Selling XMR with a markup: you get more.
        let sell = compute(&parse("1 xmr usd +5%").unwrap(), &r).unwrap();
        assert!(sell.with_premium.unwrap() > sell.market);
    }

    #[test]
    fn formatting() {
        assert_eq!(group(1234567.891, 2), "1,234,567.89");
        assert_eq!(group(999.0, 2), "999.00");
        assert_eq!(amount(0.81, Unit::Xmr), "0.8100 XMR");
        assert_eq!(amount(0.123456789, Unit::Xmr), "0.123457 XMR");
        assert_eq!(amount(300.0, Unit::Fiat(Fiat::Usd)), "$300.00 USD");
        assert_eq!(amount(15000.5, Unit::Fiat(Fiat::Try)), "₺15,000.50 TRY");
        assert_eq!(amount(12345.4, Unit::Sats), "12,345 sats");
    }
}
