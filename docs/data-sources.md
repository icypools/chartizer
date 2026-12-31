# Data sources

All free, the same on every platform; quotes may be delayed depending on the exchange. Chartizer is a personal tool, not
financial advice. Respect each source's terms of use.

| Source | What |
|---|---|
| Yahoo Finance | stock, ETF, index, futures and FX bars and quotes; search; option chains; estimates; dividends; which contracts a future has and which is its front month; each exchange's time zone, country, name and how late its prices are; the sectors a stock screen can pick; the day's trading hours (a future's from when its own 15-minute bars traded in the last month); the 3-month Treasury yield as the options' interest rate (CNBC when it is down) |
| Nasdaq Trader | the daily list of US stocks and ETFs, so a search shows them as you type |
| Wikipedia | the members of the S&P 500, with their sectors, and of the Nasdaq 100 |
| SEC EDGAR | reported financials, and older earnings dates with their EPS (asked without any personal detail) |
| Nasdaq | EPS forecasts, and the last four reports with their consensus; each report seen is kept for good, so older earnings bubbles keep their estimate and surprise. Mac and iPhone only: it doesn't answer the other platforms, which have the last four reports from Yahoo |
| CNBC | government bond yields of any country and term, such as ES10Y or DE02Y, the KOSPI 200 cash index |
| EIA | the second-month WTI settlement (to April 2024), for Yahoo's front month on its expiry days; its site refuses the app at the moment, and those days then stay as Yahoo has them |
| FRED | economic series. On the Mac and iPhone free without a key; elsewhere FRED blocks that, so they need its free API key (Settings → Data Sources) |
| Coinbase, Kraken, OKX, Binance, Hyperliquid | crypto bars and live ticks, perpetuals with funding and open interest; which markets each has |
| CoinMarketCap, CoinGecko, DefiLlama | crypto market caps and dominance (TOTAL, BTC.D and the like) |
| Deribit | DVOL, BTC and ETH options |
| Financial Modeling Prep, Parqet, CoinCap | ticker logos |
| flagcdn.com ([Flagpedia](https://flagpedia.net), public domain) | country flags, on Windows only |

## Every trading day has its candle

Daily bars are the source's own. A day it leaves out is built from that day's real intraday trades, for daily, weekly,
monthly and longer charts alike (they are all made from days), and the source's own bar takes its place once it has one:

- **Yahoo** sometimes sends a day empty, the last one most often. The core looks for weekdays without a bar in the last
  75 days that Yahoo's own list says were a session, and builds them from its half hours, closing at the official close
  where Yahoo says it (days.rs). A broker's daily bars are completed the same way. Its after-hours minutes have prices far
  off for a bar or a few, without volume: they are pulled back into line, a move that stays is kept (bars.rs `clean`).
- **CNBC** leaves the day under way out until it is over: it comes from the hourly bars. Its days start at another hour
  than midnight (15:00 New York time for Treasuries), which is read off the days it has (`bars::day_turn`). Trades it dates
  to a Saturday or Sunday are Friday's or Monday's.
- Nothing is guessed: a day without trades, a holiday, or one where the intraday bars and the days beside it disagree (a
  future in the week its contract rolls) stays out, and so does a mutual fund's (no intraday prices).

Charts are loaded again while the market is open (intraday every minute, daily and longer every 15 minutes) and once more
after the session they were loaded in or before has ended.

## When a source is down

A source that gives no answer (no connection, a timeout, HTTP 429 or 5xx) isn't one that says no. "ZZZUSD isn't listed on
Coinbase, Kraken, Binance, OKX or Hyperliquid" and every other "no data" are said only when each source that could have the
symbol answered. Otherwise the message names the one that is down: "Kraken can't be reached, so ZZZUSD couldn't be checked
there". Charts, search, the panels and AI control say it alike (`DataError` in the core's `chartizer-data`), and it isn't
kept: an exchange whose market list didn't come is asked again after 5 minutes.

CNBC has backups:

- **Quotes:** the US 3-month (US03MY), 5, 10 and 30-year yields come from Yahoo, during Cboe's hours and about 15 minutes late; the others
  wait for CNBC. Yahoo's 3-month is the bill's discount rate, a little under CNBC's yield.
- **Charts:** Yahoo for those four; FRED's daily series for the US 1, 2 and 20-year, its monthly ones for the German,
  Japanese, British, Italian and French 10-year.
- The chart's source label and the badge beside the symbol name the feed that served it ("CNBC · FRED history").

## Cache

What was downloaded is kept in the app's cache folder (`~/Library/Caches/Chartizer` on the Mac), only what the app shows
and 200 MB at most, the least recently used out first. A window shows the last copy at once and refreshes it behind; a
failed refresh keeps it. The exchanges' market lists, the US listings, the index members and a future's contracts are
fetched when something first needs them, then again after a few hours or a day; logos are checked again after a week. **Settings → Data Sources → Cache** shows the size and **Clear Cache** empties
it (settings, layouts, watchlists and the kept earnings reports stay).

## Brokerage accounts (optional)

Connect your brokers in **Settings → Data Sources**; each one's ⓘ has its steps (where to get the keys, what to paste).

- **Order.** For stocks, ETFs and indices, each kind of data (quotes, history, option chains, search) comes from the
  first connected broker in your order that has it for the symbol; Yahoo fills in the rest. The chart's label says which
  served what ("E*TRADE quotes · Yahoo history").
- **Off until connected.** A broker that isn't connected makes no request at all. Disconnecting turns it off; Reset to
  Defaults turns every broker off and keeps the connections.
- **Market data only.** Chartizer never calls an order, trade, position or balance endpoint. Two account calls exist:
  IBKR's account list, which its gateway wants before it serves data, and Public's, once, for the account ID its quote
  addresses need (unless you type it in). Nothing else of either is kept.
- **Keys and sign-ins** stay in this device's secure store (Keychain, Secret Service, Windows Credential Manager,
  Android Keystore), never in settings files, sync or the repository. Chartizer never stores or types your broker
  password: you sign in on the broker's own page, in your browser.

| Broker | Quotes | History | Options | You need | The sign-in ends |
|---|---|---|---|---|---|
| Interactive Brokers ¹ | your subscriptions | yes | — | its Client Portal Gateway running on this computer, signed in | after about 5 idle minutes (kept alive) and at IBKR's daily reset: sign in at the gateway's page |
| Schwab | real-time | yes, 20 years daily | chains | app key and secret, then a browser sign-in | about every 7 days: approve again, paste the address it ends on |
| E*TRADE | real-time once its market data agreement is accepted | — | chains with greeks | consumer key and secret, then a code from its page | at midnight Eastern: approve again, paste the code |
| tastytrade | yes | yes | chains | OAuth client secret and refresh token (read scope) | only if you delete the grant |
| Tradier | real-time | yes | chains with greeks | API access token | only if you regenerate it |
| Alpaca | IEX (SIP if you pay) | yes | — | API key ID and secret | only if you regenerate them |
| Public | real-time | — | chains with greeks | secret key | only if you revoke it |
| Webull | real-time with its OpenAPI subscription | yes | — | app key and secret; for some keys an approval in the Webull app | after 15 idle days, for keys with the approval |
| TradeStation | real-time | yes, any bar size | — | API key and secret, then a browser sign-in | normally never |
| moomoo ¹ | your subscriptions | yes | — | its OpenD program running on this computer, signed in | when OpenD says so |

¹ Mac, Linux and Windows. "—": Yahoo's is used. Webull, TradeStation and moomoo: US stocks and ETFs.

**When a sign-in ends**, that broker is no longer asked, Yahoo fills in, and one **Reconnect** bar appears at the top of
the window. Closed, it stays closed until a later sign-in ends; the chart's source label then says "E*TRADE not connected"
in red and opens Settings, which has **Reconnect** too. Short-lived tokens are renewed silently.

### Which quote is shown

- **The freshest wins.** Yahoo's quote is fetched beside the broker's, and the one whose newest trade is latest by its own
  timestamp is shown. Within 60 seconds of each other the broker wins, so two live sources don't take turns. A source
  whose time hasn't moved for three polls is asked less often until it does.
- **Outside the regular session** the price is the exchange's close, and the newest extended-hours trade goes on the line
  under it as pre, post or night, by its own time (`fresh::settle`).
- **Overnight** (US stocks and ETFs, 8 pm to 4 am New York time, Sunday to Thursday nights) Yahoo has a price without a
  time. It beats a broker that has nothing from the night, and loses to one that trades overnight itself
  (`fresh::overnight_wins`).
- **History is never mixed:** a chart's bars come whole from one source, and only the newest bar moves with the shown
  quote. The one exception: no free source has overnight bars, so intraday charts build the night's candles from the
  prices seen while the app runs (overnight.rs).
