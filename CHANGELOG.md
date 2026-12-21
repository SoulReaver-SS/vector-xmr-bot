# Changelog

Newest first. Each release's GitHub notes come from its section here.

## v0.1.14: Live fiat rates

- Fiat rates live from CoinGecko (USDT in each fiat, corrected for USDT's own USD price), refreshed every 10 min; ECB as fallback
- Replies show where the fiat rate came from: `CoinGecko · 2m ago` or `ECB <date>`
- Profile about points new users to `/help`

## v0.1.13: Questions, no-slash DMs, %15

- Ask like a question: `how much usd for .573 xmr`, `how much xmr is $300`
- In DMs, plain text works without `/convert`: just send `.573 xmr`
- Turkish-style percent: `%15`

## v0.1.12: Fix DM replies

- DM replies work again: per-message expiry only in Communities
- DMs keep the 30-day promise via a purge every 6 hours that deletes bot replies older than 30 days, with a hide request
- The `/clear` note is now a normal message, so it actually shows up

## v0.1.11: Forget DMs, 30-day replies (DM replies broken)

- The bot deletes its copy of each incoming DM right after replying
- Replies set to expire after 30 days
- ⚠️ Known issue: DM replies fail ("DMs have no per-message expiry"). Fixed in v0.1.12; don't use this release

## v0.1.10: /clear removes older bot replies

- When Vector skips the hide request for an older reply, the bot sends it itself, so the reply leaves the user's Vector app too
- Honest wording: `/clear` can't remove the user's own messages; only they can
- Includes the v0.1.9 changes plus its build fix

## v0.1.8: /clear: log hide requests

- `/clear` log also counts hide requests sent (diagnostic for replies staying in the user's app)
- (v0.1.9 failed to build and was never released)

## v0.1.7: /clear reads full history

- `/clear` now reads the bot's whole DM history from its database, not just recent messages
- Each `/clear` logs how many messages were deleted or failed

## v0.1.6: No amount means 1

- `/convert xmr` gives the price of 1 XMR; `/convert xmr eur` 1 XMR in euros
- Usage reply updated to mention `/discount`

## v0.1.5: /clear

- `/clear` in a DM deletes the conversation from the bot's side
- Known issue: only cleared messages the bot had in memory; fixed in v0.1.7

## v0.1.4: /discount, usage stats, privacy note

- `/discount 2`: save a default discount (shares one setting with `/markup`)
- Anonymous usage counts per command, per day, DM vs Community (no npubs, messages or amounts)
- Privacy note in `/help` and profile
- `/help` formatted with Markdown

## v0.1.3: Discount words

- Markdowns in words: `w/ 2 markdown`, `2% discount`, `2% off`, `markdown 2` (symbols `-2%`, `-2` already worked)
- Help and `/markup` hint updated
- CI: a push to main now only runs tests; binaries build once, on version tags

## v0.1.2: Help with examples

- `/help` rewritten with examples for every command and a sample reply
- New section listing the short forms that also work (`300usd xmr`, `$300 xmr`, `300$ -> xmr` …)

## v0.1.1: Alpha notice and contact

- Intro, `/help` and profile now say the bot is in alpha and how to reach the maintainer

## v0.1.0: First release

First public build of the bot.

- `/convert`: free-form conversions between XMR, BTC, ETH, BNB, XRP, SOL, TRX, HYPE, ZEC, DOGE, LTC, sats and USD, EUR, GBP, TRY, JPY, CAD, AUD, CHF
- Symbols and plain words both work: `$300 to xmr`, `300usd xmr`, `2.5 xmr in eur`, `1k ₺ xmr`
- Markup in symbols or words: `+3%`, `w/ 3 markup`
- `/xmr`: XMR and BTC price, or `/xmr 300` for USD → XMR
- `/markup`: save a default markup per user
- `/help` and a DM intro for non-command messages
- Prices from Kraken, CoinGecko fallback; fiat via ECB rates
- Only accepts Community invites from whitelisted npubs
- Binaries for Raspberry Pi (aarch64), plain and Tor builds, with SHA256SUMS
