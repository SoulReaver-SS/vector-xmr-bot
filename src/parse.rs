//! Free-form conversion query parser. Pure std, no network: unit tested on its own.
//!
//! Accepts things like `$300 to xmr`, `300usd xmr`, `2.5 xmr in eur`, `1k ₺ -> xmr`,
//! `0.01 btc to xmr`, `50k sats`, `$300 xmr +3%`, `$300 to xmr w/ 3 markup`.

pub use crate::coins::Coin;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unit {
    Coin(Coin),
    /// 1e-8 BTC.
    Sats,
    Fiat(Fiat),
}

impl Unit {
    pub const XMR: Unit = Unit::Coin(Coin::Xmr);
    pub const BTC: Unit = Unit::Coin(Coin::Btc);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fiat {
    Usd,
    Eur,
    Gbp,
    Try,
    Jpy,
    Cad,
    Aud,
    Chf,
}

impl Fiat {
    pub const ALL: [Fiat; 8] = [Fiat::Usd, Fiat::Eur, Fiat::Gbp, Fiat::Try, Fiat::Jpy, Fiat::Cad, Fiat::Aud, Fiat::Chf];

    pub fn code(self) -> &'static str {
        match self {
            Fiat::Usd => "USD",
            Fiat::Eur => "EUR",
            Fiat::Gbp => "GBP",
            Fiat::Try => "TRY",
            Fiat::Jpy => "JPY",
            Fiat::Cad => "CAD",
            Fiat::Aud => "AUD",
            Fiat::Chf => "CHF",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Fiat::Usd => "$",
            Fiat::Eur => "€",
            Fiat::Gbp => "£",
            Fiat::Try => "₺",
            Fiat::Jpy => "¥",
            Fiat::Cad => "C$",
            Fiat::Aud => "A$",
            Fiat::Chf => "CHF ",
        }
    }
}

impl Unit {
    pub fn is_crypto(self) -> bool {
        !matches!(self, Unit::Fiat(_))
    }

    pub fn code(self) -> &'static str {
        match self {
            Unit::Coin(c) => c.code(),
            Unit::Sats => "sats",
            Unit::Fiat(f) => f.code(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    pub amount: f64,
    pub from: Unit,
    pub to: Unit,
    /// Markup in percent, e.g. `3.0` for `+3%`.
    pub premium_pct: Option<f64>,
}

pub const USAGE: &str = "usage: /convert <amount> <unit> [to <unit>] [+N%] · or ask: how much usd for .573 xmr\n\
e.g. /convert $300 to xmr · /convert 2.5 xmr in eur · /convert 0.01 btc xmr · /convert $300 xmr +3%\n\
coins: xmr btc eth bnb xrp sol trx hype zec doge ltc (+ sats)\n\
fiat: usd eur gbp try jpy cad aud chf (or $ € £ ₺ ¥ ɱ ₿ Ξ Ł)\n\
markup: +3%, +3, w/ 3 markup · discount: -2%, -2, w/ 2 discount, 2% off\n\
/markup 3 or /discount 2 saves a default; +0% skips it once";

const SYMBOLS: [(char, Unit); 9] = [
    ('$', Unit::Fiat(Fiat::Usd)),
    ('€', Unit::Fiat(Fiat::Eur)),
    ('£', Unit::Fiat(Fiat::Gbp)),
    ('₺', Unit::Fiat(Fiat::Try)),
    ('¥', Unit::Fiat(Fiat::Jpy)),
    ('ɱ', Unit::XMR),
    ('₿', Unit::BTC),
    // Input is lowercased first, so Ξ / Ł arrive as ξ / ł.
    ('ξ', Unit::Coin(Coin::Eth)),
    ('ł', Unit::Coin(Coin::Ltc)),
];

fn unit_alias(word: &str) -> Option<Unit> {
    if let Some(c) = Coin::from_word(word) {
        return Some(Unit::Coin(c));
    }
    Some(match word {
        "sat" | "sats" | "satoshi" | "satoshis" => Unit::Sats,
        "usd" | "dollar" | "dollars" | "bucks" | "usdt" | "usdc" => Unit::Fiat(Fiat::Usd),
        "eur" | "euro" | "euros" => Unit::Fiat(Fiat::Eur),
        "gbp" | "pound" | "pounds" | "quid" => Unit::Fiat(Fiat::Gbp),
        "try" | "tl" | "lira" | "liras" => Unit::Fiat(Fiat::Try),
        "jpy" | "yen" => Unit::Fiat(Fiat::Jpy),
        "cad" => Unit::Fiat(Fiat::Cad),
        "aud" => Unit::Fiat(Fiat::Aud),
        "chf" | "franc" | "francs" => Unit::Fiat(Fiat::Chf),
        _ => return None,
    })
}

/// Words that mark the number next to them as a markup percent (`Some(1.0)`), or as a
/// markdown / discount, which is the same thing negated (`Some(-1.0)`).
fn markup_word_sign(word: &str) -> Option<f64> {
    match word {
        "markup" | "mark-up" | "premium" | "prem" | "margin" | "fee" => Some(1.0),
        "markdown" | "mark-down" | "discount" | "off" => Some(-1.0),
        _ => None,
    }
}

/// Filler that reads naturally but carries no meaning: "w/ 3 markup", "plus 2% premium".
fn is_filler(word: &str) -> bool {
    matches!(word, "with" | "at" | "plus" | "and" | "a" | "of" | "is" | "worth")
}

/// A token that names a unit: a one-char symbol or a word/code.
fn token_unit(t: &str) -> Option<Unit> {
    if t.chars().count() == 1 {
        let c = t.chars().next()?;
        SYMBOLS.iter().find(|(s, _)| *s == c).map(|(_, u)| *u)
    } else {
        unit_alias(t)
    }
}

fn is_connector(word: &str) -> bool {
    matches!(word, "to" | "in" | "into" | "as" | "for")
}

/// `300`, `1.5`, `1k`, `2.5m`, `.5` → value. Commas are stripped before this runs.
fn parse_amount(tok: &str) -> Option<f64> {
    let (num, mult) = match tok.chars().last()? {
        'k' => (&tok[..tok.len() - 1], 1e3),
        'm' => (&tok[..tok.len() - 1], 1e6),
        _ => (tok, 1.0),
    };
    if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let v: f64 = num.parse().ok()?;
    (v.is_finite() && v > 0.0).then_some(v * mult)
}

/// `+3%`, `-1.5%`, `3%`, and signed bare numbers `+3` / `-2` → percent.
fn parse_premium(tok: &str) -> Option<f64> {
    // "%15" is how Turkish (and some other languages) write 15%.
    let body = match (tok.strip_suffix('%'), tok.strip_prefix('%')) {
        (Some(b), _) => b,
        (None, Some(b)) => b,
        (None, None) if tok.starts_with('+') || tok.starts_with('-') => tok,
        _ => return None,
    };
    parse_percent_number(body)
}

/// A percent value with or without `%`/sign: `3`, `3%`, `+3`, `2.5`. Used next to a markup word.
fn parse_percent_number(tok: &str) -> Option<f64> {
    let body = tok.strip_suffix('%').or_else(|| tok.strip_prefix('%')).unwrap_or(tok);
    let v: f64 = body.strip_prefix('+').unwrap_or(body).parse().ok()?;
    (v.is_finite() && v.abs() < 100.0).then_some(v)
}

/// Split a glued token like `300usd` / `2.5xmr` into number and word. Keeps `1k` / `2m` whole.
fn split_glued(tok: &str) -> Vec<String> {
    let starts_numeric = tok.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '.');
    if !starts_numeric || parse_amount(tok).is_some() || tok.ends_with('%') {
        return vec![tok.to_string()];
    }
    match tok.find(|c: char| c.is_alphabetic()) {
        Some(i) => vec![tok[..i].to_string(), tok[i..].to_string()],
        None => vec![tok.to_string()],
    }
}

fn normalize(input: &str) -> String {
    let mut s = input.trim().to_lowercase();
    for arrow in ["→", "->", "=>", "="] {
        s = s.replace(arrow, " to ");
    }
    // "w/ 3 markup", "w/3%" → "with ..."; "3 %" → "3%".
    s = s.replace("w/", " with ");
    // Question marks and the like: "how much usd for .573 xmr?"
    s = s.replace(['?', '!'], " ");
    // "3 %" → "3%" (only after a digit, so "xmr %15" stays two tokens).
    let mut collapsed = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        if *ch == ' ' && chars.get(i + 1) == Some(&'%') && i > 0 && chars[i - 1].is_ascii_digit() {
            continue;
        }
        collapsed.push(*ch);
    }
    s = collapsed;
    // Thousands separators: "1,250.50" → "1250.50".
    s = s.replace(',', "");
    // Two-letter dollar prefixes before the bare `$` split.
    s = s.replace("c$", " cad ").replace("a$", " aud ");
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        if SYMBOLS.iter().any(|(c, _)| *c == ch) {
            out.push(' ');
            out.push(ch);
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn parse(input: &str) -> Result<Query, String> {
    let normalized = normalize(input);
    let mut tokens: Vec<String> = normalized.split_whitespace().flat_map(split_glued).collect();
    if tokens.is_empty() {
        return Err(format!("need an amount and a unit\n{USAGE}"));
    }

    // "how much usd for .573 xmr": the unit right after "how much" is the target, the rest is
    // what you have. Leading "for" / "is" / "in" after it are just the question's grammar.
    let mut asked_target: Option<Unit> = None;
    let asked = tokens.len() >= 2 && tokens[0] == "how" && tokens[1] == "much";
    if asked {
        tokens.drain(0..2);
        if let Some(u) = tokens.first().and_then(|t| token_unit(t)) {
            asked_target = Some(u);
            tokens.remove(0);
        }
        while tokens.first().is_some_and(|t| is_connector(t) || is_filler(t)) {
            tokens.remove(0);
        }
    }

    // Plain-text markup: "w/ 3 markup", "markup 3", "3% premium". The number next to the
    // markup word is a percent, so it's pulled out before amounts are read.
    let mut premium: Option<f64> = None;
    while let Some((k, sign)) = tokens.iter().enumerate().find_map(|(i, t)| markup_word_sign(t).map(|s| (i, s))) {
        let after = tokens.get(k + 1).and_then(|t| parse_percent_number(t));
        let before = k.checked_sub(1).and_then(|i| parse_percent_number(&tokens[i]));
        let (value, idx) = match (after, before) {
            (Some(v), _) => (v, k + 1),
            (None, Some(v)) => (v, k - 1),
            (None, None) => return Err(format!("how much? e.g. w/ 3 markup or w/ 2 markdown\n{USAGE}")),
        };
        // "markdown 2" and "markdown -2" both mean -2%.
        let value = if sign < 0.0 { -value.abs() } else { value };
        if premium.replace(value).is_some() {
            return Err(format!("only one markup, please\n{USAGE}"));
        }
        let (lo, hi) = (k.min(idx), k.max(idx));
        tokens.drain(lo..=hi);
    }

    let mut amount: Option<f64> = None;
    let mut from: Option<Unit> = None;
    let mut to: Option<Unit> = None;
    let mut saw_connector = false;
    // A bare "+3" / "-5" w/o %: a markup next to an amount, but on its own more likely a typo'd amount.
    let mut bare_signed = false;

    for tok in &tokens {
        let t = tok.as_str();
        let unit = token_unit(t);

        if let Some(u) = unit {
            if from.is_none() && !saw_connector {
                from = Some(u);
            } else if to.is_none() {
                to = Some(u);
            } else {
                return Err(format!("too many units in \"{input}\"\n{USAGE}"));
            }
        } else if is_filler(t) {
            continue;
        } else if is_connector(t) {
            if from.is_none() {
                return Err(format!("which unit are you converting from?\n{USAGE}"));
            }
            saw_connector = true;
        } else if let Some(p) = parse_premium(t) {
            bare_signed |= !t.ends_with('%');
            if premium.replace(p).is_some() {
                return Err(format!("only one premium, e.g. +3%\n{USAGE}"));
            }
        } else if let Some(a) = parse_amount(t) {
            if amount.replace(a).is_some() {
                return Err(format!("only one amount, please\n{USAGE}"));
            }
        } else {
            return Err(format!("don't know \"{t}\"\n{USAGE}"));
        }
    }

    if let Some(t) = asked_target {
        if to.is_some() {
            return Err(format!("two targets: say how much of one thing\n{USAGE}"));
        }
        to = Some(t);
    }
    let from = from.ok_or_else(|| {
        if asked {
            format!("how much of what? e.g. how much usd for .573 xmr\n{USAGE}")
        } else {
            format!("missing a unit\n{USAGE}")
        }
    })?;
    if amount.is_none() && bare_signed {
        return Err(format!("amount must be above 0\n{USAGE}"));
    }
    // No amount means 1: "/convert xmr" is the price of 1 XMR, "/convert xmr eur" in euros.
    let amount = amount.unwrap_or(1.0);
    if saw_connector && to.is_none() {
        return Err(format!("convert to what?\n{USAGE}"));
    }
    let to = match to {
        Some(t) => t,
        None if from.is_crypto() => Unit::Fiat(Fiat::Usd),
        None => Unit::XMR,
    };

    if from == to {
        return Err(format!("{} to {} is the same thing", from.code(), to.code()));
    }
    if !from.is_crypto() && !to.is_crypto() {
        return Err("fiat to fiat isn't supported, this bot only does crypto pairs".to_string());
    }

    Ok(Query { amount, from, to, premium_pct: premium })
}

#[cfg(test)]
mod tests {
    use super::*;

    const USD: Unit = Unit::Fiat(Fiat::Usd);
    const EUR: Unit = Unit::Fiat(Fiat::Eur);
    const TRY: Unit = Unit::Fiat(Fiat::Try);

    fn q(s: &str) -> Query {
        parse(s).unwrap_or_else(|e| panic!("{s:?} failed: {e}"))
    }

    #[test]
    fn accepted_forms() {
        let cases: &[(&str, f64, Unit, Unit)] = &[
            ("$300 to xmr", 300.0, USD, Unit::XMR),
            ("300 usd xmr", 300.0, USD, Unit::XMR),
            ("300$ -> xmr", 300.0, USD, Unit::XMR),
            ("300usd to xmr", 300.0, USD, Unit::XMR),
            ("300 USD → XMR", 300.0, USD, Unit::XMR),
            ("2.5 xmr", 2.5, Unit::XMR, USD),
            ("2.5xmr in eur", 2.5, Unit::XMR, EUR),
            ("1k ₺ to xmr", 1000.0, TRY, Unit::XMR),
            ("1000 lira", 1000.0, TRY, Unit::XMR),
            ("0.01 btc to xmr", 0.01, Unit::BTC, Unit::XMR),
            ("1,250.50 usd to xmr", 1250.5, USD, Unit::XMR),
            ("€50", 50.0, EUR, Unit::XMR),
            ("xmr 3", 3.0, Unit::XMR, USD),
            ("50k sats", 50_000.0, Unit::Sats, USD),
            ("1 btc sats", 1.0, Unit::BTC, Unit::Sats),
            ("ɱ1.5 = $", 1.5, Unit::XMR, USD),
            ("c$100 to xmr", 100.0, Unit::Fiat(Fiat::Cad), Unit::XMR),
            ("2 monero in dollars", 2.0, Unit::XMR, USD),
            ("3 sol to xmr", 3.0, Unit::Coin(Coin::Sol), Unit::XMR),
            ("1 zcash in lira", 1.0, Unit::Coin(Coin::Zec), TRY),
            ("Ξ2 to btc", 2.0, Unit::Coin(Coin::Eth), Unit::BTC),
            ("1k doge", 1000.0, Unit::Coin(Coin::Doge), USD),
            ("$50 to ltc w/ 2 markup", 50.0, USD, Unit::Coin(Coin::Ltc)),
            ("10 HYPE xmr", 10.0, Unit::Coin(Coin::Hype), Unit::XMR),
            ("xmr", 1.0, Unit::XMR, USD),
            ("xmr usd", 1.0, Unit::XMR, USD),
            ("xmr eur", 1.0, Unit::XMR, EUR),
            ("btc to xmr", 1.0, Unit::BTC, Unit::XMR),
            ("sol w/ 3 markup", 1.0, Unit::Coin(Coin::Sol), USD),
        ];
        for (input, amount, from, to) in cases {
            let got = q(input);
            assert_eq!((got.amount, got.from, got.to), (*amount, *from, *to), "{input}");
        }
    }

    #[test]
    fn premium() {
        assert_eq!(q("$300 to xmr +3%").premium_pct, Some(3.0));
        assert_eq!(q("$300 xmr -1.5%").premium_pct, Some(-1.5));
        assert_eq!(q("$300 xmr 2%").premium_pct, Some(2.0));
        assert_eq!(q("$300 xmr").premium_pct, None);
        assert_eq!(q("$300 xmr +0%").premium_pct, Some(0.0));
        assert_eq!(q("$300 xmr +3").premium_pct, Some(3.0));
    }

    #[test]
    fn how_much_questions() {
        let cases: &[(&str, f64, Unit, Unit)] = &[
            ("how much usd for .573 xmr", 0.573, Unit::XMR, USD),
            ("how much usd for .573 xmr?", 0.573, Unit::XMR, USD),
            ("how much xmr is $300", 300.0, USD, Unit::XMR),
            ("how much lira for 1 xmr", 1.0, Unit::XMR, TRY),
            ("how much btc is 2 xmr", 2.0, Unit::XMR, Unit::BTC),
            ("how much is .573 xmr", 0.573, Unit::XMR, USD),
            ("how much is .573 xmr worth in usd", 0.573, Unit::XMR, USD),
            ("how much for xmr", 1.0, Unit::XMR, USD),
            ("How much USD for 0.573 XMR", 0.573, Unit::XMR, USD),
        ];
        for (input, amount, from, to) in cases {
            let got = q(input);
            assert_eq!((got.amount, got.from, got.to), (*amount, *from, *to), "{input}");
        }
        assert_eq!(q("how much xmr for $300 w/ 15 markup").premium_pct, Some(15.0));
        assert!(parse("how much usd").is_err());
        assert!(parse("how much usd for .573 xmr in eur").is_err());
    }

    #[test]
    fn turkish_percent() {
        assert_eq!(q(".573 xmr %15").premium_pct, Some(15.0));
        assert_eq!(q(".573 xmr w/ %15 markup").premium_pct, Some(15.0));
        assert_eq!(q(".573 xmr %15").amount, 0.573);
        assert_eq!(q("$300 xmr 3 %").premium_pct, Some(3.0));
    }

    #[test]
    fn plain_text_markup() {
        let cases: &[(&str, f64)] = &[
            ("$300 to xmr w/ 3 markup", 3.0),
            ("$300 to xmr w/3 markup", 3.0),
            ("$300 to xmr with 3 markup", 3.0),
            ("$300 to xmr with 3% markup", 3.0),
            ("$300 to xmr with 3 % markup", 3.0),
            ("$300 to xmr markup 3", 3.0),
            ("$300 to xmr markup 2.5%", 2.5),
            ("300 usd xmr plus 4 premium", 4.0),
            ("$300 xmr at 1.5 fee", 1.5),
            ("1 xmr to usd w/ 2 markup", 2.0),
        ];
        for (input, pct) in cases {
            let got = q(input);
            assert_eq!(got.premium_pct, Some(*pct), "{input}");
            assert!(got.amount > 0.0 && got.amount != *pct, "{input}: amount {}", got.amount);
        }
        let got = q("$300 to xmr w/ 3 markup");
        assert_eq!((got.amount, got.from, got.to), (300.0, USD, Unit::XMR));
        assert!(parse("$300 to xmr w/ markup").is_err());
        for (input, pct) in [
            ("$300 to xmr w/ 2 markdown", -2.0),
            ("$300 xmr 2% discount", -2.0),
            ("$300 xmr markdown 1.5", -1.5),
            ("$300 xmr 2% off", -2.0),
            ("$300 xmr -2%", -2.0),
            ("$300 xmr -2", -2.0),
        ] {
            assert_eq!(q(input).premium_pct, Some(pct), "{input}");
            assert_eq!(q(input).amount, 300.0, "{input}");
        }
        assert!(parse("$300 xmr +3% w/ 2 markup").is_err());
    }

    #[test]
    fn rejected_forms() {
        for bad in ["", "300", "$300 to eur", "300 xmr to xmr", "300 pepe", "$300 to", "1 2 xmr", "-5 xmr", "0 xmr"] {
            assert!(parse(bad).is_err(), "{bad:?} should fail");
        }
    }
}
