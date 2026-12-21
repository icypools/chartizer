# Chartizer

A charting app with native apps for the Mac, iPhone (and iPad), Linux, Windows and Android: candlestick charts with
drawing tools, indicators, moving averages, compares and formulas, watchlists with sections, live crypto,
extended-hours stock data, financials, options and futures curves, all from free data sources.

## One core, five native apps

The logic (data feeds, symbols, bar cleaning, indicators, the chart's layout and drawing, options math, portfolios,
saved files and sync) is one Rust core (`core/`). Each platform has its own app over it, built with that platform's
toolkit, so it looks and behaves like a native app there:

| Platform | App | Toolkit | Look |
|---|---|---|---|
| Mac (macOS 14+, Apple silicon) | `apps/apple` (Swift package) | SwiftUI | Liquid Glass on macOS 26, materials before |
| iPhone and iPad (iOS 17+) | `apps/apple/ios` (XcodeGen project) | SwiftUI | Liquid Glass on iOS 26 |
| Linux | `apps/linux` (Rust) | GTK 4 + libadwaita | GNOME / Adwaita |
| Windows 10 / 11 | `apps/windows` (C#) | WinUI 3, Win2D | Fluent, Mica |
| Android 9+ | `apps/android` (Kotlin) | Jetpack Compose | Material 3 |

Every feature lands on all five in the same change, unless a platform is left out for a recorded reason.
[docs/parity.md](docs/parity.md) lists every feature, where it stands on each platform and the reason for each
exception (all of them on the phones, listed under [Features](#features)).

## Features

Every feature is meant to be on all five apps: Mac, iPhone and iPad, Linux, Windows and Android. The deliberate
exceptions, all on the phones: no several windows or window tabs, no keyboard shortcuts, no AI control, no Interactive
Brokers (its gateway runs on a computer), up to 4 charts per window on the iPhone (6 on the iPad), and on the iPhone
the drawing tools don't fold to one button. Each app uses its platform's own design.

A line not yet seen working on every platform says where it was seen.
[docs/parity.md](docs/parity.md) has the full table; [docs/features.md](docs/features.md) has the details.

**Charts**
- 13 chart types: candles, bars, line, area, baseline, Heikin-Ashi and more
- 24 timeframes from 1 minute to 12 months, plus your own (any whole number of minutes, hours, days, weeks or months,
  such as 7m, 90m, 4D), with starred favorites and foldable groups in the picker *(seen on: Mac, Linux, Windows,
  Android)*
- Log, percent, inverted and auto scale; stretch the price axis
- Pan, zoom, crosshair and OHLC legend; zoom kept per chart *(seen on: Mac, Linux, Android)*
- Several charts per window (up to 16), each with its own timeframe if you like; saved layouts
- Several windows and window tabs
- Time axis in the exchange's, UTC, your own or any time zone, with your own zone as a second row
- Extended-hours bars and shading for US stocks, including the overnight session (8 PM–4 AM ET, Sun–Thu), with its
  own shading opacity
- Extended-hours price line on daily and longer charts
- A source label on the chart: where the data comes from and which session it shows
- Earnings and dividend markers with details
- Click a line, the volume or a pane to select it; delete it or change its visual order *(seen on: iPhone, Linux,
  Windows, Android)*

**Indicators**
- Indicators in their own panes or on the price chart, with every input, line style and level editable
- A new chart shows candles and volume. Moving averages (8 types) and volume are indicators too: remove them or
  add them (one 50 SMA to start, more lines from its settings) *(seen on: Mac, Linux, Windows, Android)*
- Anchored VWAP with standard-deviation bands
- Volume profiles: visible range and fixed period *(seen on: Mac, Linux, Windows, Android)*
- Net dollar volume, summed across crypto exchanges with a wash-trading filter
- Save any indicator's settings as your default *(seen on: Mac, Linux, Windows, Android)*

**Drawings, compares and formulas**
- 11 drawing tools with magnet mode
- Compare symbols on one chart
- Formula symbols such as `AAPL/COST`

**Watchlists and search**
- Several watchlists with sections, side by side as tabs
- Live price and change, tick flash, logos, flags, extended-hours prices, delayed badges
- Symbol search across stocks, futures, FX, bonds, crypto and economic data (FRED series)

**Data**
- Free sources: Yahoo, Coinbase, Kraken, Binance, OKX, Hyperliquid, CNBC, Deribit, FRED (a free key on Linux, Windows
  and Android) *(seen on: Mac, Linux, Windows, Android)*
- Live crypto, spot and perpetuals, with funding and open interest; pick the exchange per coin *(seen on: Mac, Linux,
  Windows, Android)*
- Index names (US 100, US 500, US 30, US 2000): pick the futures or the cash index, or the perpetual for US 100 and US
  500 *(seen on: Mac, Linux, Windows, Android)*
- Nikkei 225 (JP225) and KOSPI 200 (KR200): the perpetual (mark price), the futures (Nikkei) or the cash index *(seen
  on: Mac, Linux, Windows, Android)*
- Optional brokerage accounts for live quotes, read-only: Schwab, E*TRADE, tastytrade, Tradier, Alpaca, Interactive
  Brokers, Public, Webull, TradeStation, moomoo; the ones you have set up sit in a "Connected" section you rank, the rest
  below it
- The freshest quote wins between a broker and Yahoo; a prompt when a broker sign-in ends, then a red
  "not connected" mark on the chart's source label that opens Settings → Data Sources *(seen on: iPhone, Linux,
  Windows, Android)*
- A cache that shows the last copy at once, capped at 200 MB *(seen on: iPhone, Linux, Windows, Android)*
- Quiet when idle: nothing is fetched or drawn while no chart can be seen

**Financials, options and futures**
- Financials: overview, earnings, estimates, dividends, income statement *(seen on: Mac, Linux, Windows, Android)*
- Options chain with IV and greeks
- Options strategy builder: 35 presets, payoff at expiry and on any date, saved strategies *(seen on: Mac, Linux,
  Windows, Android)*
- Futures curves with historical overlays
- Futures contract switch: front month, next, third or a dated contract, from the chart's symbol or a watchlist row

**Portfolios**
- Portfolios charted as symbols (`PF:NAME`): weights, long and short, rebalancing, dividends, other currencies
- A new portfolio from a watchlist (equally weighted) or a sector basket such as XLK (weighted by market cap)
- A portfolio list with returns and each holding's P&L *(seen on: Mac, Linux, Windows, Android)*

**Screener**
- A stock screener over US stocks, US ETFs, the S&P 500, the Nasdaq 100, a sector basket (XLK, XLF …) or one of your
  watchlists: filters on price, volume, fundamentals and technicals (on hourly, daily, weekly, quarterly or yearly bars), ten built-in
  screens, your own saved ones, and the matches sent to the chart or a watchlist

**Settings and sync**
- Themes in light and dark, following the system; custom themes with an editor, export and import *(seen on: Mac,
  Linux, Windows, Android)*
- Every setting with Reset to Defaults (it asks first); settings export and import *(seen on: Mac, Linux, Windows, Android)*
- Undo and redo of your own changes
- Sync between devices: iCloud Drive on the Mac and iPhone, a folder you pick on Linux, Windows and Android *(seen on:
  Mac, Linux, Windows, Android)*
- Damaged files kept aside, never written over

**AI control**
- An AI agent can do and read everything you can, through the `chartizer-mcp` server (off by default, every change
  undoable; the phones have none). See [docs/mcp.md](docs/mcp.md).

## Build

Every app needs Rust ([rustup](https://rustup.rs)): the core is compiled into each of them. From the repository root:

```sh
./build.sh mac [--install]   # Mac app; --install moves it to /Applications
./build.sh ios [sim]         # iPhone / iPad app (unsigned .ipa, or a simulator app)
./build.sh linux [--check]   # Linux app; --check: cargo check only, also on a Mac
./build.sh windows           # Windows app, on Windows from Git Bash
./build.sh android           # Android app
./clean.sh mac|ios|apple|linux|windows|android|core|all   # removes that build output
```

What each platform needs, how to put the app on your iPhone, and the tests and hooks:
[docs/build.md](docs/build.md).

## Data sources

All free; quotes may be delayed depending on the exchange: Yahoo Finance, SEC EDGAR, Nasdaq, CNBC, EIA, FRED,
Coinbase, Kraken, OKX, Binance, Hyperliquid, Deribit, and optionally your own brokerage accounts for live quotes
(read-only, market data only). What each one serves, the cache and the brokers in detail:
[docs/data-sources.md](docs/data-sources.md).

Chartizer is a personal tool, not financial advice. Respect each source's terms of use.

## Sync, settings and files

Everything you change is saved on the device, and every setting has a shipped default with Reset to defaults. Sync
(off by default) keeps watchlists, layouts, portfolios, strategies, themes, saved screens and settings the same on
your devices through iCloud Drive or a folder you pick. The files, where they live and how sync merges them:
[docs/sync-and-files.md](docs/sync-and-files.md).

## AI control (MCP)

On the Mac, Linux and Windows an AI agent such as Claude Code can do and read everything you can, through the
`chartizer-mcp` server that ships with the app. It is off by default (Settings → Allow AI control), local to your user
account, and every change is undoable. Setup and every tool: [docs/mcp.md](docs/mcp.md).

## Privacy

- API keys, broker sign-ins and the FRED key are kept only in the operating system's secure store: the Keychain on
  the Mac and iPhone, the Secret Service (GNOME Keyring, KWallet) on Linux, Credential Manager on Windows, an Android
  Keystore key on Android. Never in settings files, sync, exports, AI control or the repository.
- Market data only: Chartizer never calls a broker's order, trade, position or balance endpoints (IBKR's gateway
  needs its account list read first; nothing else of the account is asked).
- AI control is off by default and local to your user account; nothing listens on the network.
- Settings, watchlists and layouts stay on the device unless you turn on sync (your own iCloud Drive or folder).
- A damaged settings file is restored only from your own sync folder, and only while sync is on.

## License

MIT, see [LICENSE](LICENSE). Bundled third-party files (the Windows app's country flags, from flag-icons, MIT) and
their licenses: [THIRD_PARTY.md](THIRD_PARTY.md).
