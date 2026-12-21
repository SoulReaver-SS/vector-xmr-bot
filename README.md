# vector-xmr-bot

XMR (plus top coins) price and conversion bot for [Vector](https://vectorapp.io), built on
`vector_sdk` 0.14. Its commands show up in Vector's `/` picker.

## Commands

| Command | Does |
| --- | --- |
| `/convert $300 to xmr` | Free-form conversion (see below) |
| `/xmr` | XMR and BTC price |
| `/xmr 300` | 300 USD → XMR |
| `/markup 3` | Save your default markup (+3%). `/markup` shows it, `/markup 0` clears it |
| `/discount 2` | Save a default discount (−2%) instead. Shares one setting with `/markup` |
| `/clear` | Wipes the DM from the bot's side and removes the bot's replies from the user's Vector app (hide request). The user's own messages can only be deleted by the user. DMs only |
| `/help` | What the bot is and its commands |

Any other message in a DM gets the same intro: it says the bot isn't an AI chatbot and lists
the commands (at most once a minute per chat). In Communities, ordinary chat is ignored.

`/convert` accepts: `$300 to xmr`, `300usd xmr`, `300$ -> xmr`, `2.5 xmr in eur`,
`1k ₺ to xmr`, `0.01 btc to xmr`, `50k sats`, `1 btc to sats`, `1,250.50 usd to xmr`,
`$300 xmr +3%`, `.573 xmr %15`, `how much usd for .573 xmr`, `how much xmr is $300`. In a DM,
plain text works w/o the command (`.573 xmr`); anything it can't read gets the intro. Coins: xmr btc eth bnb xrp sol trx hype zec doge ltc, plus sats. Fiat: usd eur gbp try jpy
cad aud chf. Symbols: $ € £ ₺ ¥ ɱ ₿ Ξ Ł. `/convert 1 sol` gives a coin's price.
No target means crypto → USD, fiat → XMR. Fiat → fiat is refused.

Markup can be written with symbols (`+3%`, `+3`) or in words (`w/ 3 markup`,
`with 3% premium`, `markup 3`, `plus 2 fee`). A number next to a markup word is always a
percent, so `3` means 3%.

Markup marks up XMR's price (in pairs w/o XMR, the coin being bought, or sold for fiat): buying XMR gets less, selling
gets more. A saved default applies whenever a `/convert` or `/xmr` has no `+N%`;
`+0%` skips it for one query. Defaults are stored per npub in `$VECTOR_DATA_DIR/markups.json`.

## Privacy

- **DMs aren't kept.** The Vector SDK stores every DM in the bot's database by default, so
  after each reply the bot deletes its own copy of the incoming DM (the sender's app keeps theirs).
- **Replies go away after 30 days.** In Communities via a NIP-40 expiry on the message. DMs
  have no per-message expiry, so every 6 hours the bot deletes its DM replies older than 30
  days, with a hide request so they leave the user's Vector app too.
- `/markup` / `/discount` store the user's npub with that one setting until `/markup 0`.
- In Communities the bot sees channel messages like any member; those aren't deleted by it.

## Usage stats

The bot counts how often each command runs, per UTC day, split by DM vs Community, in
`$VECTOR_DATA_DIR/stats.json`. Only counts: no npubs, chat ids, amounts or query text.
Keys: `convert`, `convert_text` (a no-slash conversion in a DM), `convert_error` (input it couldn't parse), `xmr`, `markup`, `discount`,
`clear`, `help`, `intro` (the DM intro sent for a non-command message).

**[Pi]** `sudo cat /var/lib/private/vector-xmr-bot/stats.json`

## Prices

1. Kraken public ticker (last trade), no key, all coins in one request
2. Pyth Hermes for XMR/BTC, only if `PYTH_API_KEY` is set (paid since Aug 2026)
3. CoinGecko `simple/price`, no key, fills any coin the sources above missed

To add a coin: one entry in `src/coins.rs`.

Fiat crosses (EUR, GBP, TRY…) are live: CoinGecko's USDT price in each fiat, divided by
USDT's USD price so a small depeg cancels out, refreshed every 10 min. If CoinGecko fails,
ECB reference rates via Frankfurter (daily, none on weekends) are used, and the reply says so. Crypto prices are cached 60s; if every source is down, a price up to 15 min old is served
with its age shown. All requests use the SDK's HTTP client, so with `USE_TOR=1` they go over
Tor like the rest of the bot's traffic.

## Build and release

GitHub Actions (`.github/workflows/build.yml`) runs the tests, then builds two `aarch64`
binaries on a native arm64 runner: `plain` and `tor` (`--features tor`).

Pushing a version tag also publishes them as a GitHub Release, with a `SHA256SUMS` file.
The release title and notes come from that tag's section in `CHANGELOG.md`, so add a
`## v0.1.x: Title` section there before tagging:

```sh
git tag v0.1.0
git push origin v0.1.0
```

## Deploy on the Pi

**[Pi]** First install (no GitHub login needed, the repo and releases are public):

```sh
git clone https://github.com/SoulReaver-SS/vector-xmr-bot.git ~/vector-xmr-bot
cd ~/vector-xmr-bot
curl -fLO https://github.com/SoulReaver-SS/vector-xmr-bot/releases/latest/download/vector-xmr-bot-aarch64-plain
curl -fLO https://github.com/SoulReaver-SS/vector-xmr-bot/releases/latest/download/SHA256SUMS
sha256sum --ignore-missing -c SHA256SUMS
sudo install -m 755 vector-xmr-bot-aarch64-plain /usr/local/bin/vector-xmr-bot
sudo install -m 600 .env.example /etc/vector-xmr-bot.env
sudo micro /etc/vector-xmr-bot.env          # set VECTOR_WHITELIST etc.
sudo cp deploy/vector-xmr-bot.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now vector-xmr-bot
journalctl -u vector-xmr-bot -f             # prints "online as npub1…"
```

**[Pi]** Update to the latest release:

```sh
cd ~/vector-xmr-bot && git pull
curl -fLO https://github.com/SoulReaver-SS/vector-xmr-bot/releases/latest/download/vector-xmr-bot-aarch64-plain
curl -fLO https://github.com/SoulReaver-SS/vector-xmr-bot/releases/latest/download/SHA256SUMS
sha256sum --ignore-missing -c SHA256SUMS
sudo install -m 755 vector-xmr-bot-aarch64-plain /usr/local/bin/vector-xmr-bot
sudo systemctl restart vector-xmr-bot
```

Use `-tor` instead of `-plain` for the Tor build (and set `USE_TOR=1`).

**[Vector app]** Add the bot to a Community: invite its npub from an account listed in
`VECTOR_WHITELIST` (it auto-joins), then type `/` in a channel. DMs work with no setup.

## Config

See `.env.example`. `VECTOR_WHITELIST` is the important one: without it, invites wait
for manual acceptance, and with `.public()` anyone could pull the bot into their rooms.
