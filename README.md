# vector-xmr-bot

XMR (plus top coins) price and conversion bot for [Vector](https://vectorapp.io), built on
`vector_sdk` 0.14. Its commands show up in Vector's `/` picker.

## Commands

| Command | What it does |
| --- | --- |
| `/convert <query>` | Convert between coins and money ([examples](#convert)) |
| `/xmr` | XMR and BTC price right now |
| `/xmr 300` | How much XMR $300 buys |
| `/markup 3` | Save a default +3% markup, shown on every conversion you run |
| `/discount 2` | Save a default 2% discount instead (same setting as `/markup`) |
| `/markup` | Show your current default; `/markup 0` turns it off |
| `/clear` | DMs only: wipe the conversation from the bot's side and remove its replies from your Vector app |
| `/help` | What the bot is, w/ examples |

All commands show up in Vector's `/` picker w/ hints for each argument.

### /convert

| You type | You get |
| --- | --- |
| `/convert $300 to xmr` | How much XMR $300 buys |
| `/convert .573 xmr` | 0.573 XMR in USD |
| `/convert 2.5 xmr in eur` | 2.5 XMR in euros |
| `/convert 0.01 btc to xmr` | Coin to coin |
| `/convert sol` | Price of 1 SOL (no amount means 1) |
| `/convert xmr try` | Price of 1 XMR in lira |
| `/convert 50k sats` | Sats to USD (`k` = thousand, `m` = million) |
| `/convert how much usd for .573 xmr` | Ask it like a question |
| `/convert how much xmr is $300` | Same, the other way |
| `/convert $300 to xmr w/ 15 markup` | Also shows the amount after a 15% markup |

Example reply:

```
0.5730 XMR = $211.26 USD
with +15% (your default): $242.95 USD
1 XMR = $368.70 · Kraken · just now
```

**Writing it your way.** These all mean the same: `300usd xmr` · `300 usd xmr` · `$300 xmr` ·
`300$ -> xmr` · `300 dollars in xmr` · `1,250.50 usd xmr` also works. `to` / `in` are optional.
With no target, coins convert to USD and money converts to XMR. Fiat to fiat is refused.

**Markup and discount**, per query:

| Markup | Discount |
| --- | --- |
| `+3%` · `+3` · `%3` | `-2%` · `-2` |
| `w/ 3 markup` · `markup 3` | `w/ 2 discount` · `2% off` |
| `3% premium` · `plus 2 fee` | `w/ 2 markdown` · `markdown 2` |

A number next to a markup word is always a percent, so `3` means 3%, and `%3` (the Turkish
way) works too. Markup raises XMR's price: buying XMR gets you less, selling it gets you more.
In pairs w/o XMR it applies to the coin you're getting. A saved default (`/markup`,
`/discount`) applies whenever a query has none; `+0%` skips it once.

**No slash in DMs.** In a DM you can just send `.573 xmr` or `how much usd for .573 xmr`.
Anything the bot can't read as a conversion gets the intro (at most once a minute), which
says it's a command bot, not an AI chatbot. In Communities, ordinary chat is ignored and only
commands get an answer.

**Supported**

- Coins: XMR, BTC, ETH, BNB, XRP, SOL, TRX, HYPE, ZEC, DOGE, LTC, plus sats
- Fiat: USD, EUR, GBP, TRY, JPY, CAD, AUD, CHF
- Symbols: `$ € £ ₺ ¥ ɱ ₿ Ξ Ł`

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
