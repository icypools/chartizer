# Data sources

All free; quotes may be delayed depending on the exchange. The same feeds on every platform (the core's
chartizer-data).

- Yahoo Finance: stock, ETF, index, futures and FX bars and quotes; symbol search; option chains; estimates; dividends
- Nasdaq Trader: the daily list of US-listed stocks and ETFs, so a search shows them as you type, before Yahoo answers
- SEC EDGAR: reported financials (10-Q / 10-K) and the older earnings dates, each with the EPS that quarter
  reported. The app asks as itself, with no email or other personal detail
- Nasdaq: consensus EPS forecasts for later quarters and years, and the last four reports with their consensus. Each
  report seen is kept on this machine (`estimates/` in the cache folder, which "Clear cache" leaves alone), so older
  earnings bubbles keep their estimate and surprise from then on
- CNBC: government bond yields (FRED or Yahoo when CNBC is down), the KOSPI 200 cash index (Yahoo keeps only days of its history)
- EIA: the second-month WTI settlement, which stands in for Yahoo's front-month crude oil on its expiry days
- FRED (St. Louis Fed): economic series. Optional free API key (Settings → Data Sources; request one at
  fredaccount.stlouisfed.org/apikeys). The Mac and iPhone use FRED's free download first and the key's API only when
  that fails; on Linux, Windows and Android FRED blocks the free download, so FRED series need the key there. The key
  stays in the device's secure store.
- Coinbase, Kraken, OKX, Binance, Hyperliquid (public market data): crypto bars and live ticks, perpetuals with
  funding and open interest
- CoinMarketCap, CoinGecko, DefiLlama: crypto market caps and dominance (TOTAL, BTC.D and the like)
- Deribit: DVOL, BTC and ETH options
- Ticker logos: Financial Modeling Prep and Parqet (stocks), CoinCap (crypto)
- Optionally your own brokerage accounts (below)

Chartizer is a personal tool, not financial advice. Respect each source's terms of use.

## Cache

Downloads are kept in the cache folder (`~/Library/Caches/Chartizer` on the Mac, the app's cache folder elsewhere),
the same way on every platform (the core's `cache.rs`): only what the app shows, compactly. Financials keep the
merged numbers the Financials window draws (a few KB a symbol; SEC filings keep the parsed revenue, EPS and income
series, not SEC's multi-MB raw answer; each ticker's SEC company number once looked up), chart events (dividends, earnings, splits) their short history, ticker logos
their 36 px image. The Financials window shows the last copy at once with a small spinner while it refreshes (a
failed refresh keeps it); event markers appear under the chart when they arrive and never hold the chart back. Logos
are checked again in the background after a week (If-Modified-Since, else the bytes compared) and replaced only when
they changed. The exchanges' market lists and
the US listings are downloaded again once a day (`day_list.rs`), and no chart waits for them: until they are in, a
coin's market is asked of each exchange directly. A coin's chart starts with the newest page of its own exchange; the
pages before it and the older history of other exchanges come after and are kept (half a day) while the app runs. The folder is capped at 200 MB: the least recently used files go first, checked on writes. **Settings →
Data Sources → Cache** shows its size and **Clear cache** empties it (settings, layouts and watchlists aren't in it).

## Brokerage accounts (optional)

Connect the brokerage accounts you have in **Settings → Data Sources**, on every platform. Interactive Brokers is
first by default (Mac, Linux and Windows: its gateway runs on a computer), then Schwab, E*TRADE, tastytrade, Tradier,
Alpaca, Public, Webull, TradeStation and moomoo (Mac, Linux and Windows: through moomoo's OpenD program on the
computer). The list has two sections. "Connected" holds the brokers you have set up (keys or a sign-in saved,
one whose sign-in has since ended included): they are numbered, and the arrows move them, which is the order they
serve in. "Not connected" holds the rest, with no rank. Public serves quotes and option chains with greeks; Webull (with its OpenAPI market-data subscription and,
where the key has it, a one-time approval in the Webull app), TradeStation and moomoo serve quotes and chart history,
for US stocks and ETFs. For stocks, ETFs and indices, each kind of data (quotes, chart history, option
chains, symbol search) comes from the first connected broker, in the order you set, that offers it and carries the
symbol; Yahoo fills in the rest, and the chart says which source served what ("E*TRADE quotes · Yahoo history").
Every broker is off until it is connected: its switch stays off and can't be used until you connect it with your keys
or sign-in (the gear), which switches it on; disconnecting turns it off, and Reset to defaults switches every broker
off (connections are kept). A broker that isn't connected makes no network request at all. Market data only:
Chartizer never calls an order, trade, position or balance endpoint (the two account calls are IBKR's account list,
which its gateway requires before it serves market data, and Public's, read once for the account ID its quote
addresses need unless you type that ID in yourself; nothing else of either answer is kept). Keys and sign-ins are kept in this device's secure store
(Keychain, the Secret Service on Linux, Windows Credential Manager, an Android Keystore key), never in settings files,
sync or the repository.

**Freshest quote wins.** For a symbol a broker carries, Yahoo's quote is fetched as well, and the one whose newest
trade or quote is latest is shown, judged from each source's own timestamp (E*TRADE's `timeOfLastTrade` /
`ehQuote.timeOfLastTrade` / `dateTimeUTC`, Yahoo's `regularMarketTime` and newest bar, the other brokers' trade or
quote times). Nothing uses a clock time or a table of market hours: when the broker's prices stop at 8 pm and Yahoo's
keep moving, Yahoo's are shown; when the broker's move ahead again, it's back. Within 60 seconds of each other the
broker wins, so two live sources don't take turns; a broker that fails, has expired or has nothing just loses until
its timestamp moves ahead again (a quote with no timestamp keeps its place by order). A source whose timestamp hasn't
moved for 3 polls is asked less often (every 2nd, 4th, up to 9th poll) until it moves, so a broker never gets more
requests than before. The chart's label says the source and the session that source reports ("E*TRADE quotes ·
after hours · Yahoo history", "Yahoo · overnight"): E*TRADE's `quoteStatus`, Yahoo's trading periods in its answer.
**Overnight (US stocks and ETFs).** Yahoo's chart answers stop at 8 pm and its quote API has no overnight field;
the overnight price (Blue Ocean ATS, 8 pm–4 am New York time, Sunday to Thursday nights) is the chart answer's
`meta.fulldayPrice`, without a trade time. During that window (a table of hours, the one exception:
`symbols::us_overnight_periods`) it is the quote's extended-hours price, labelled "night", session "overnight",
traded when the app first saw it at that price; symbols are asked at the open cadence through it. With a broker
connected, Yahoo is still asked and the freshest quote wins as above; a broker with nothing from the overnight session
(its newest price still the regular close, even under a fresh snapshot time, or no time at all) loses to Yahoo's
overnight price (`fresh::overnight_wins`), while a broker that trades overnight itself keeps the freshest-wins rule.
No overnight bar history exists for free, so the intraday charts' overnight candles are built from those prices
(chartizer-data `overnight.rs`) after the newest bar of whichever source served the history, Yahoo or a broker,
clock-aligned at the chart's timeframe, from the moment the app sees them; they last for the app's run. Chart history is never spliced from two sources otherwise: a series comes whole from the first broker that serves bars (or
Yahoo), and only its newest bar moves with the shown quote between reloads (the extended-hours
price on the bar its trade falls in, by the trade's own time).

Outside the regular session a broker's quote is settled against Yahoo's (`fresh::settle`): the price is the exchange's
close (E*TRADE lowers it by the dividend the evening before an ex-dividend day, as CNBC does), and the one last price
most brokers give goes on the line under it as pre, post or night by its own trade time (`ext_label_at`; E*TRADE's
overnight trades come as plain extended-hours ones). Yahoo and E*TRADE can carry different overnight trades, or only
one of them any.

| Broker | Quotes | Chart history | Options | Sign-in |
| --- | --- | --- | --- | --- |
| E*TRADE | real-time once the market data agreement is accepted, else delayed | — (Yahoo) | chains with greeks | your consumer key and secret, then a code from E*TRADE's page; ends at midnight Eastern each day (Reconnect) |
| tastytrade | yes | yes (DXLink candles) | chains | personal OAuth client secret + refresh token (read scope); doesn't expire |
| Schwab | real-time | yes, 20 years daily | chains | your app key and secret, then a browser sign-in; about every 7 days (Reconnect) |
| Tradier | real-time | yes | chains with greeks | API access token |
| Alpaca | IEX on the free plan (SIP if you pay) | yes | — | API key ID and secret |
| Interactive Brokers (Mac, Linux, Windows) | your IBKR subscriptions | yes | — (Yahoo) | IBKR's Client Portal Gateway running on the same computer, signed in at https://localhost:5000 in the browser |
| Public | real-time | — (Yahoo) | chains with greeks | your Public account's secret key (and the account ID, optional) |
| Webull | real-time with Webull's OpenAPI market-data subscription | yes | — (Yahoo) | OpenAPI app key and secret; where the key has it, a one-time approval in the Webull app |
| TradeStation | real-time | yes, any bar size | — (Yahoo) | your API key and secret, then a browser sign-in; normally lasts until you revoke it |
| moomoo (Mac, Linux, Windows) | your moomoo subscriptions | yes | — (Yahoo) | moomoo's OpenD program running on the same computer, signed in with your moomoo login |

**When a sign-in ends.** Chartizer never stores or types your broker password, and never automates a broker's login
page: you sign in on the broker's own page, in your browser. What it does instead: while the app runs it keeps sign-ins
alive where the broker allows (E*TRADE's token is renewed before its two idle hours run out, IBKR's gateway is
tickled every minute, Schwab's and tastytrade's short access tokens are refreshed when needed). When a broker ends a
sign-in anyway (it says so in its answer: a refused token), that broker stops being asked, Yahoo fills in and the
chart's label says so, and a single **Reconnect <broker>** bar appears at the top of the window (at start, or when it
happens while the app runs). Close it and it stays closed until that broker ends a later sign-in; Settings → Data
Sources still has **Reconnect**, and the chart's source label (bottom left) shows a red "E*TRADE not connected"
that opens it. Reconnecting switches the broker back on by itself. AI control can see that a broker
needs reconnecting (`list_data_sources`, `sign_in`) but can't reconnect it.

| Broker | What ends | How often | Renewed silently | What you do |
| --- | --- | --- | --- | --- |
| E*TRADE | access token | after 2 idle hours (renewable), and at midnight US Eastern | yes, the idle limit (`renew_access_token`) | Reconnect: approve on E*TRADE's page, paste its code (E*TRADE shows a code unless its customer service ties a callback address to your key; Chartizer uses the code) |
| Schwab | refresh token | about every 7 days (Schwab's rule; can't be extended) | the 30-minute access token | Reconnect: approve on Schwab's page, paste the address it ends on (Schwab requires an https callback, which an app can't receive on 127.0.0.1 without a certificate warning) |
| Interactive Brokers | gateway session | after ~5 idle minutes, and IBKR's daily reset | yes, the idle limit (`/tickle`) | Reconnect: sign in at the gateway's page; Chartizer notices and switches it back on by itself (it never starts an IBKR session itself: IBKR allows one per username) |
| tastytrade | nothing on a schedule (refresh tokens don't expire) | only if you delete the grant or regenerate the secret | the 15-minute access token | paste a new refresh token (Create Grant) |
| Tradier | nothing (token lasts until regenerated) | — | — | paste the new token |
| Alpaca | nothing (keys last until regenerated) | — | — | paste the new keys |
| Public | nothing (until the secret key is revoked) | — | the 1-hour access token | paste a new secret key |
| Webull | the two-step token | after 15 idle days | — | Connect again and approve in the Webull app |
| TradeStation | refresh token | never by default (daily on a key set to rotating tokens) | the 20-minute access token | Reconnect: approve on TradeStation's page, paste the address it ends on |
| moomoo | OpenD's own sign-in | when OpenD says so | — | sign in to OpenD, then Connect |

**Connecting a broker.** The steps for each broker (where to get its keys, what to paste, what to expect) are in the app: Settings → Data Sources → the broker's ⓘ.
