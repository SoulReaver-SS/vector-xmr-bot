//! The coin table. Adding a coin = one entry in `ALL` plus its match arms below.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Coin {
    Xmr,
    Btc,
    Eth,
    Bnb,
    Xrp,
    Sol,
    Trx,
    Hype,
    Zec,
    Doge,
    Ltc,
}

impl Coin {
    pub const ALL: [Coin; 11] = [
        Coin::Xmr,
        Coin::Btc,
        Coin::Eth,
        Coin::Bnb,
        Coin::Xrp,
        Coin::Sol,
        Coin::Trx,
        Coin::Hype,
        Coin::Zec,
        Coin::Doge,
        Coin::Ltc,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Coin::Xmr => "XMR",
            Coin::Btc => "BTC",
            Coin::Eth => "ETH",
            Coin::Bnb => "BNB",
            Coin::Xrp => "XRP",
            Coin::Sol => "SOL",
            Coin::Trx => "TRX",
            Coin::Hype => "HYPE",
            Coin::Zec => "ZEC",
            Coin::Doge => "DOGE",
            Coin::Ltc => "LTC",
        }
    }

    /// Lowercase words (besides the code itself) that mean this coin.
    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            Coin::Xmr => &["monero", "moneroj"],
            Coin::Btc => &["xbt", "bitcoin", "bitcoins"],
            Coin::Eth => &["ether", "ethereum"],
            Coin::Bnb => &["binancecoin"],
            Coin::Xrp => &["ripple"],
            Coin::Sol => &["solana"],
            Coin::Trx => &["tron"],
            Coin::Hype => &["hyperliquid"],
            Coin::Zec => &["zcash"],
            Coin::Doge => &["dogecoin", "xdg"],
            Coin::Ltc => &["litecoin"],
        }
    }

    /// (pair to request, key Kraken answers under). Kraken renames some pairs in its reply.
    pub fn kraken(self) -> (&'static str, &'static str) {
        match self {
            Coin::Xmr => ("XMRUSD", "XXMRZUSD"),
            Coin::Btc => ("XBTUSD", "XXBTZUSD"),
            Coin::Eth => ("ETHUSD", "XETHZUSD"),
            Coin::Bnb => ("BNBUSD", "BNBUSD"),
            Coin::Xrp => ("XRPUSD", "XXRPZUSD"),
            Coin::Sol => ("SOLUSD", "SOLUSD"),
            Coin::Trx => ("TRXUSD", "TRXUSD"),
            Coin::Hype => ("HYPEUSD", "HYPEUSD"),
            Coin::Zec => ("ZECUSD", "XZECZUSD"),
            Coin::Doge => ("XDGUSD", "XDGUSD"),
            Coin::Ltc => ("LTCUSD", "XLTCZUSD"),
        }
    }

    pub fn coingecko_id(self) -> &'static str {
        match self {
            Coin::Xmr => "monero",
            Coin::Btc => "bitcoin",
            Coin::Eth => "ethereum",
            Coin::Bnb => "binancecoin",
            Coin::Xrp => "ripple",
            Coin::Sol => "solana",
            Coin::Trx => "tron",
            Coin::Hype => "hyperliquid",
            Coin::Zec => "zcash",
            Coin::Doge => "dogecoin",
            Coin::Ltc => "litecoin",
        }
    }

    /// Pyth Hermes feed id, for the coins it's wired up for (only used with PYTH_API_KEY).
    pub fn pyth_id(self) -> Option<&'static str> {
        match self {
            Coin::Xmr => Some("0x46b8cc9347f04391764a0361e0b17c3ba394b001e7c304f7650f6376e37c321d"),
            Coin::Btc => Some("0xe62df6c8b4a85fe1a67db44dc12de5db330f7ac66b72dc658afedf0f4a415b43"),
            _ => None,
        }
    }

    /// Decimals to show an amount of this coin with (trailing zeros trimmed down to `min`).
    pub fn decimals(self) -> (usize, usize) {
        match self {
            Coin::Btc => (8, 2),
            Coin::Doge | Coin::Trx | Coin::Xrp => (2, 2),
            _ => (6, 4),
        }
    }

    pub fn from_word(word: &str) -> Option<Coin> {
        Coin::ALL
            .into_iter()
            .find(|c| c.code().eq_ignore_ascii_case(word) || c.aliases().contains(&word))
    }
}
