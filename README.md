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

Checked so far (2026-12-20), in the running apps (a Mac test copy; the iPhone, Linux, Windows and Android CI
screenshots and tests of the same build): of 47 claims (45 feature lines, plus the folding drawing tools and keyboard
shortcuts above), 44 were seen working on the Mac, 28 on the iPhone (4 more are phone exceptions), 47 on Linux, 46 on
Windows and 44 on Android (3 more are phone exceptions); 25 on all five, and 29 on every platform that has them. A
line not yet seen working everywhere says where it was seen. On the iPhone that mostly means no capture shows it yet,
not that it is missing.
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
- Extended-hours bars and shading for US stocks
- Extended-hours price line on daily and longer charts
- A source label on the chart: where the data comes from and which session it shows
- Earnings and dividend markers with details
- Click a line, the volume or a pane to select it; delete it or change its visual order *(seen on: iPhone, Linux,
  Windows, Android)*

**Indicators**
- Indicators in their own panes or on the price chart, with every input, line style and level editable
- Moving averages (8 types) and volume are indicators too: remove them or add them back *(seen on: Mac, Linux,
  Windows, Android)*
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
  Brokers, Public, Webull, TradeStation, moomoo; the ones you have connected are listed first
- The freshest quote wins between a broker and Yahoo; a prompt when a broker sign-in ends *(seen on: iPhone, Linux,
  Windows, Android)*
- A cache that shows the last copy at once, capped at 200 MB *(seen on: iPhone, Linux, Windows, Android)*
- Quiet when idle: nothing is fetched or drawn while no chart can be seen

**Financials, options and futures**
- Financials: overview, earnings, estimates, dividends, income statement *(seen on: Mac, Linux, Windows, Android)*
- Options chain with IV and greeks
- Options strategy builder: 35 presets, payoff at expiry and on any date, saved strategies *(seen on: Mac, Linux,
  Windows, Android)*
- Futures curves with historical overlays

**Portfolios**
- Portfolios charted as symbols (`PF:NAME`): weights, long and short, rebalancing, dividends, other currencies
- A new portfolio from a watchlist: its symbols, equally weighted, then edited like any other
- A portfolio list with returns and each holding's P&L *(seen on: Mac, Linux, Windows, Android)*

**Screener**
- A stock screener over US stocks, US ETFs or one of your watchlists: filters on price, volume, fundamentals and
  technicals, ten built-in screens, your own saved ones, and the matches sent to the chart or a watchlist

**Settings and sync**
- Themes in light and dark, following the system; custom themes with an editor, export and import *(seen on: Mac,
  Linux, Windows, Android)*
- Every setting with Reset to defaults; settings export and import *(seen on: Mac, Linux, Windows, Android)*
- Undo and redo of your own changes
- Sync between devices: iCloud Drive on the Mac and iPhone, a folder you pick on Linux, Windows and Android *(seen on:
  Mac, Linux, Windows, Android)*
- Damaged files kept aside, never written over

**AI control**
- An AI agent can do and read everything you can, through the `chartizer-mcp` server (off by default, every change
  undoable; the phones have none). See [AI control (MCP)](#ai-control-mcp).

## iPhone and iPad

The iOS app (iOS 17+, iPhone and iPad) shares the Mac app's Swift code for data, charts, financials, options and
futures curves (`apps/apple/Sources/ChartizerCore`) and the same Rust core, with a tab bar: **Watchlists**, **Chart**,
**Search**, **Settings**. From a chart, the buttons at the top open the futures curve, the options chain, financials or
the portfolio, when the symbol has them; the sliders button has undo and redo, indicators, chart type, grid and
layouts, chart style, compare, portfolios and invert, and the buttons on the chart switch percent, log, extended
hours and auto scale. Pinch to zoom, drag to pan, long-press a watchlist row for more, swipe to remove. Settings and
watchlists are saved on the device. There is no AI control on the iPhone (nor on Android): a phone app gets no new
way in.

Build (needs Xcode 26 or later with the iOS platform, `brew install xcodegen`, and rustup with the iOS targets: see
[Build](#build); the Xcode project builds the Rust core in a build phase):

```sh
./build.sh ios          # unsigned dist/Chartizer-iOS.ipa, for sideloading
./build.sh ios sim      # dist/Chartizer-iOS-sim.app for the simulator
```

Install on your phone, either way:

- **Xcode** (simplest): run `./build.sh ios` once (it generates `apps/apple/ios/ChartizerMobile.xcodeproj`), open that project,
  select the ChartizerMobile target → Signing & Capabilities → Team: your Apple ID (a free "Personal Team" works),
  plug in the phone, pick it as the destination and press Run. On the phone, turn on Settings → Privacy & Security →
  Developer Mode, and trust your developer profile under Settings → General → VPN & Device Management.
- **Sideloadly, AltStore or SideStore**: open `dist/Chartizer-iOS.ipa` in one of them and sign it with your Apple ID.

With a free Apple ID the app's signature lasts 7 days; run it from Xcode again (or refresh in AltStore/SideStore) to
renew it. Your watchlists and settings stay on the phone.

## Sync between devices

Settings → **Sync via iCloud Drive** (off by default) keeps watchlists, layouts, option strategies, portfolios, custom
themes, chart settings and preferences the same on every device, through the folder iCloud Drive/Chartizer. On
iPhone, pick that folder once in the Files picker. On Linux, Windows and Android, Settings → Sync syncs through a
folder you pick (Dropbox, OneDrive, Syncthing, a mounted iCloud Drive …), with the same files and format, so all five
can share one folder. It needs no paid developer account. Each device keeps its own copy, so it works offline; changes
are merged item by item (a symbol added on one device and another removed on the other both count) and a copy of the
previous version is kept as `<file>.bak` in the folder. What a screen shows (symbol, timeframe, window sizes, tabs)
stays per device, and so does the AI-control switch. **Export settings…** / **Import…** (on all five) do the same
through a single file.

A copy that doesn't read (cut short by a crash or a full disk, half synced) is never taken from the folder or sent to
it. If one of your own files doesn't read when Chartizer opens it and sync is on, it is restored from the folder's
copy when that copy reads; your device's own keys (the selected watchlist and layout, the screen's symbol and
timeframe, column widths) are not taken from it. You are told ("restored from your sync folder"), and the damaged file
is still kept next to the original (see [Settings and files](#settings-and-files)). On the Mac and iPhone, `prefs.json`
holds the sync switch itself, so it isn't restored this way: turn sync back on and the next pass merges the
folder's copy back in (nothing in the folder is deleted). Only the synced files themselves go to and from the folder:
never a damaged copy kept aside, a temporary file or a `.bak`.

## Build

Every app needs Rust ([rustup](https://rustup.rs)): the core is compiled into each of them. CI builds all five
(`.github/workflows/`: `apple.yml`, `linux.yml`, `windows.yml`, `android.yml`, plus `core.yml` for the core's tests on
Linux, Windows and macOS, and `chart-compare.yml`, run by hand, to compare two builds' charts). Linux, Windows and
Android upload downloadable builds and screenshots; the Mac and iPhone jobs build unsigned and upload the iOS
screenshots.

From the repository root, `./build.sh <app>` builds one app and `./clean.sh <app>` removes its build output. Each app's
folder has its own `build.sh` and `clean.sh` (`apps/apple` also `build-ios.sh`), which run that platform's usual tools,
the same commands as CI, and say what is missing when this machine can't build it:

```sh
./build.sh mac [--install]   # Mac app (apps/apple/build.sh)
./build.sh ios [sim]         # iPhone / iPad app (apps/apple/build-ios.sh)
./build.sh linux [--check]   # Linux app (apps/linux/build.sh); --check: cargo check only, also on a Mac
./build.sh windows           # Windows app, on Windows from Git Bash (apps/windows/build.sh)
./build.sh android           # Android app (apps/android/build.sh)
./clean.sh mac|ios|apple|linux|windows|android|core|all   # removes that build output inside the project, prints the space freed
```

`./build.sh` and `./clean.sh` with no argument print their usage. `./clean.sh` removes only regenerable output inside
the repository (never the installed app, your settings or anything tracked by git); `core` is `core/target`, `all`
is every app, the core and `dist`.

### Mac and iPhone

The Swift package is `apps/apple`; the scripts run from the repository root. The Mac app runs on macOS 14+ (Apple
silicon); building it needs the macOS 26 SDK or later (Xcode 26+, or its Command Line Tools; Xcode and
`brew install xcodegen` for the iPhone app, see [iPhone and iPad](#iphone-and-ipad)) and rustup with the Apple targets
(the core is linked in as a static library):

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
```

```sh
./build.sh mac          # builds dist/Chartizer.app (builds the Rust core first: scripts/build-rust-core.sh)
./build.sh mac --install   # builds and moves it to /Applications/Chartizer.app (refused while Chartizer runs); no copy left in dist
CHARTIZER_DIST=/tmp/out ./build.sh mac   # the same as the first, into /tmp/out/Chartizer.app (./build.sh ios takes it too)
./clean.sh apple        # removes apps/apple/.build, apps/apple/build, the generated iOS project, the Apple Rust targets' output and the apps in dist (not /Applications)
open dist/Chartizer.app
```

`swift build --package-path apps/apple` / `swift test --package-path apps/apple` need
`apps/apple/build/rust/ChartizerFFI.xcframework` (made by `scripts/build-rust-core.sh macos` or `./build.sh mac`) and stop
with a message saying so when it is missing. The Swift code is the shell (views, windows, menus, platform services)
over the core.

### Linux

Needs GTK 4.12+ and libadwaita 1.5+ (Ubuntu 24.04 or newer, as in CI) and Rust:

```sh
sudo apt install libgtk-4-dev libadwaita-1-dev     # or your distribution's GTK 4 and libadwaita packages
./build.sh linux    # apps/linux/target/release/chartizer, and core/target/release/chartizer-mcp (the AI-control bridge, shipped beside the app)
```

It runs `cargo build --release` in `apps/linux`, then `cargo build --release -p chartizer-mcp` in `core`.

CI also packages an AppImage and a tarball (`linux.yml`).

### Windows

Needs Windows 10 (2004) or later, Visual Studio 2022 or its Build Tools (MSBuild, the .NET 8 SDK) and Rust; the Windows
App SDK and Win2D come from NuGet (`/restore`):

```sh
./build.sh windows    # from Git Bash: apps/windows/Chartizer/bin/…/Chartizer.exe
```

It runs `cargo build --release -p chartizer-ffi -p chartizer-mcp` in `core` (chartizer_ffi.dll, chartizer-mcp.exe),
then `msbuild Chartizer.csproj -restore -p:Configuration=Release -p:Platform=x64 -p:RuntimeIdentifier=win-x64` in
`apps/windows/Chartizer` (MSBuild from PATH, or found through Visual Studio's vswhere).

The app is unpackaged and self-contained; CI uploads it as a zip (`windows.yml`). Windows draws flag emoji as two
letters, so the app bundles the flags it can show as small images (`Assets/Flags`, [THIRD_PARTY.md](THIRD_PARTY.md)).

### Android

Needs JDK 17, the Android SDK and NDK (`ANDROID_NDK_HOME`), Gradle (CI uses 8.11.1; there is no wrapper) and
`cargo install cargo-ndk`, with the Rust targets `aarch64-linux-android` and `x86_64-linux-android`
(`rustup target add …`):

```sh
./build.sh android    # apps/android/app/build/outputs/apk/debug/app-debug.apk
```

It runs `cargo ndk -t arm64-v8a -t x86_64 -P 28 -o ../apps/android/app/src/main/jniLibs build --release -p chartizer-ffi`
in `core`, then `gradle --no-daemon assembleDebug` in `apps/android` (`ANDROID_HOME` and `ANDROID_NDK_HOME`, or
Android Studio's default SDK folder).

### Checks

Run `scripts/install-hooks.sh` once after cloning. The hooks enforce the definition of done (CLAUDE.md):
a commit that changes the UI of some platforms but not all five needs a `Parity: …` line saying where else it lands
(or the docs/parity.md exception), and `scripts/check-dod.sh` must pass before a commit or push. Tests: `cargo test --workspace` in `core/`,
`swift test --package-path apps/apple`; `scripts/ios-smoke.sh` checks a fresh iOS install on a throwaway simulator
(first-run defaults the same as the Mac, every tab opens) and `scripts/ios-ui-tests.sh` runs the iOS gesture tests.

## Data sources

All free; quotes may be delayed depending on the exchange. The same feeds on every platform (the core's
chartizer-data).

- Yahoo Finance: stock, ETF, index, futures and FX bars and quotes; symbol search; option chains; estimates; dividends
- SEC EDGAR: reported financials (10-Q / 10-K) and earnings dates. SEC answers only clients that give a contact
  email: enter yours under Settings → Data Sources (it is sent to SEC only); without it there are no SEC financials or
  earnings dates
- Nasdaq: consensus EPS forecasts for later quarters and years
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

### Cache

Downloads are kept in the cache folder (`~/Library/Caches/Chartizer` on the Mac, the app's cache folder elsewhere),
the same way on every platform (the core's `cache.rs`): only what the app shows, compactly. Financials keep the
merged numbers the Financials window draws (a few KB a symbol; SEC filings keep the parsed revenue, EPS and income
series, not SEC's multi-MB raw answer), chart events (dividends, earnings, splits) their short history, ticker logos
their 36 px image. The Financials window shows the last copy at once with a small spinner while it refreshes (a
failed refresh keeps it); event markers appear under the chart when they arrive and never hold the chart back. Logos
are checked again in the background after a week (If-Modified-Since, else the bytes compared) and replaced only when
they changed. The folder is capped at 200 MB: the least recently used files go first, checked on writes. **Settings →
Data Sources → Cache** shows its size and **Clear cache** empties it (settings, layouts and watchlists aren't in it).

### Brokerage accounts (optional)

Connect the brokerage accounts you have in **Settings → Data Sources**, on every platform. Interactive Brokers is
first by default (Mac, Linux and Windows: its gateway runs on a computer), then Schwab, E*TRADE, tastytrade, Tradier,
Alpaca, Public, Webull, TradeStation and moomoo (Mac, Linux and Windows: through moomoo's OpenD program on the
computer); move them in any order. The list shows the brokers you have connected first, then the rest, each group in
your order. Public serves quotes and option chains with greeks; Webull (with its OpenAPI market-data subscription and,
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
sync or the repository. None of them has been tried with a live account yet; each is built from its API reference
and tested against recorded responses.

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
Chart history is never spliced from two sources: a series comes whole from the first broker that serves bars (or
Yahoo), and only its newest bar moves with the shown quote between reloads (on the Mac and iPhone, the extended-hours
price on the bar its trade falls in, by the trade's own time).

| Broker | Quotes | Chart history | Options | Sign-in |
| --- | --- | --- | --- | --- |
| E*TRADE | real-time once the market data agreement is accepted, else delayed | — (Yahoo) | chains with greeks | your consumer key and secret, then a code from E*TRADE's page; ends at midnight Eastern each day (Reconnect) |
| tastytrade | yes | yes (DXLink candles) | chains | personal OAuth client secret + refresh token (read scope); doesn't expire |
| Schwab | real-time | yes, 20 years daily | chains | your app key and secret, then a browser sign-in; about every 7 days (Reconnect) |
| Tradier | real-time | yes | chains with greeks | API access token |
| Alpaca | IEX on the free plan (SIP if you pay) | yes | — | API key ID and secret |
| Interactive Brokers (Mac, Linux, Windows) | your IBKR subscriptions | yes | — (Yahoo) | IBKR's Client Portal Gateway running on the same computer, signed in at https://localhost:5000 in the browser |

**When a sign-in ends.** Chartizer never stores or types your broker password, and never automates a broker's login
page: you sign in on the broker's own page, in your browser. What it does instead: while the app runs it keeps sign-ins
alive where the broker allows (E*TRADE's token is renewed before its two idle hours run out, IBKR's gateway is
tickled every minute, Schwab's and tastytrade's short access tokens are refreshed when needed). When a broker ends a
sign-in anyway (it says so in its answer: a refused token), that broker stops being asked, Yahoo fills in and the
chart's label says so, and a single **Reconnect <broker>** bar appears at the top of the window (at start, or when it
happens while the app runs). Close it and it stays closed until that broker ends a later sign-in; Settings → Data
Sources still has **Reconnect**. Reconnecting switches the broker back on by itself. AI control can see that a broker
needs reconnecting (`list_data_sources`, `sign_in`) but can't reconnect it.

| Broker | What ends | How often | Renewed silently | What you do |
| --- | --- | --- | --- | --- |
| E*TRADE | access token | after 2 idle hours (renewable), and at midnight US Eastern | yes, the idle limit (`renew_access_token`) | Reconnect: approve on E*TRADE's page, paste its code (E*TRADE shows a code unless its customer service ties a callback address to your key; Chartizer uses the code) |
| Schwab | refresh token | about every 7 days (Schwab's rule; can't be extended) | the 30-minute access token | Reconnect: approve on Schwab's page, paste the address it ends on (Schwab requires an https callback, which an app can't receive on 127.0.0.1 without a certificate warning) |
| Interactive Brokers | gateway session | after ~5 idle minutes, and IBKR's daily reset | yes, the idle limit (`/tickle`) | Reconnect: sign in at the gateway's page; Chartizer notices and switches it back on by itself (it never starts an IBKR session itself: IBKR allows one per username) |
| tastytrade | nothing on a schedule (refresh tokens don't expire) | only if you delete the grant or regenerate the secret | the 15-minute access token | paste a new refresh token (Create Grant) |
| Tradier | nothing (token lasts until regenerated) | — | — | paste the new token |
| Alpaca | nothing (keys last until regenerated) | — | — | paste the new keys |

**Connecting a broker.** The steps for each broker (where to get its keys, what to paste, what to expect) are in the app: Settings → Data Sources → the broker's ⓘ.

## AI control (MCP)

On the Mac, Linux and Windows, Chartizer can be driven by an AI agent such as Claude Code or Claude Desktop through
the Model Context Protocol. It is off by default. The iPhone and Android have no AI control (no new way into the
phone).

1. In Chartizer, open Settings and turn on **Allow AI control (MCP)** (Settings → AI Control on the Mac; saved as
   `aiControl` in prefs.json, per device, never synced; Reset to defaults turns it off). The app then listens on a
   local channel only your user account can open. Nothing listens on the network:
   - Mac: the socket `~/Library/Application Support/Chartizer/control.sock`
   - Linux: `$XDG_RUNTIME_DIR/chartizer/control.sock` (else `~/.config/chartizer/control.sock`; mode 0600 in a 0700
     folder)
   - Windows: the named pipe `\\.\pipe\chartizer-control-<user name>`, opened to your account only
   - `CHARTIZER_SOCKET` overrides the socket or pipe for both the app and the bridge.
2. Register the bridge, `chartizer-mcp` (the same Rust program, `core/chartizer-mcp`, on every platform). It ships
   with the app: inside the Mac app (`Chartizer.app/Contents/MacOS/chartizer-mcp`), in the Linux tarball (and inside
   the AppImage: `--appimage-extract usr/bin/chartizer-mcp`) and in the Windows zip (`chartizer-mcp.exe`):

   ```bash
   claude mcp add chartizer -- /Applications/Chartizer.app/Contents/MacOS/chartizer-mcp
   ```

   Use the path where your copy lives. For Claude Desktop, add it under `mcpServers`:
   `{ "mcpServers": { "chartizer": { "command": "/path/to/chartizer-mcp" } } }`.

What an agent can't do: read or change API keys, broker sign-ins, the FRED key or the AI-control switch itself; those
stay with you in Settings (connecting a broker needs your keys and sign-in). It can't clear the cache or remove the
damaged files kept aside either (both destructive).

The agent gets one tool for each feature:

- **Reading:** chart state, bars, quotes, events, financials, analyst estimates (`get_estimates`), futures curves, symbol search, screenshots.
- **Changing:** symbol, timeframe, chart type and style, scale toggles, indicators and their panes (`list_panes`, `move_pane`,
  the price chart included), moving averages,
  the moving averages and the volume as indicators like the others (`list_indicator_types` lists them as
  `ma` and `volume`; `remove_indicator` takes them off, the volume's band going to the price; `add_indicator` puts them
  back, the averages as your default set; `update_indicator` with `visible` hides or shows them; each step undoable),
  compares, drawings, layouts, watchlists and sections, panels, preferences, reset to defaults.
- **Options:** `get_option_expiries`, `get_option_chain`, `get_greeks` (price/IV/greeks from inputs),
  `build_strategy` (preset or legs), `list_strategy_presets`, `apply_preset`, `add_option_leg`, `remove_option_leg`, `get_payoff`, `save_strategy`,
  `list_strategies`, `load_strategy`, `delete_strategy`, `set_payoff_range` (payoff chart zoom), `set_option_columns`,
  `set_option_strikes` (±N or all; `get_option_chain` takes `all_strikes`); `open_panel` with `options`.
- **Symbols:** `describe_symbol` also returns the parsed instrument (asset class, root, venue, contract month,
  option fields) and each data source's symbol for it (Yahoo, Schwab, E*TRADE, Tradier, Alpaca, tastytrade; IBKR by lookup).
- **Settings:** `open_settings` (open the Settings window on a section: general, appearance, chart, data, sync, ai;
  or close it), `get_settings` (every setting by section, with its value and whether it can be set), `set_setting`
  (section, key, value; undoable). Keys, sign-ins and AI control itself stay with the person.
- **Data sources:** `list_data_sources` (brokers, their order and status, `sign_in`: connected, needs_reconnect or
  never_connected (read-only: reconnecting is the person's, from the app's prompt or Settings), which source served a symbol's quotes,
  history and options, and `source_label`: the chart's source label as the app shows it bottom left of the chart,
  e.g. "Yahoo · pre-market", "E*TRADE · after hours · Yahoo history", "Coinbase · BTC/USD · spot · live"), `set_data_sources` (order, on / off: only a connected broker can be switched on),
  `disconnect_broker`. Connecting and reconnecting need your keys and sign-in, in the app only.
- **Portfolios:** `list_portfolios`, `list_screen_fields`, `list_screens`, `create_portfolio` (`from_watchlist` holds a watchlist's symbols, equally
  weighted), `update_portfolio`, `delete_portfolio`,
  `get_portfolio_series` (value, drifted weights, P&L, rebalances, the geometric index, optionally net dollar volume);
  `get_net_volume` for any symbol or portfolio (venues counted and filtered); `add_indicator` / `update_indicator` take
  the Net Dollar Volume options (`mode`, `all_venues`, `perps`, `filter_outliers`, `exclude_venues`); `open_panel` with `portfolio`.
- **Screener:** `list_screens` (yours and the built-in ones), `list_screen_fields` (what a filter can be on, with
  units and choices), `run_screen` (a saved or built-in screen by `name`, or one described in the call: `universe`
  `us_stocks` / `us_etfs` / `watchlist:<name>`, `filters` such as `{"field": "market_cap", "min": "10B"}`, `sort`,
  `desc`, `limit`; the answer has the matching symbols, ready for `watchlist_add` or `set_symbol`), `save_screen`,
  `rename_screen`, `delete_screen`; `open_panel` with `screener` (`query`: the screen to open).
- **Price axis:** `get_price_scale`, `set_price_scale` (auto-fit, or a stretch and shift of the fitted range; also per indicator pane).
- **Timeframes:** `get_timeframes` (the picker's groups, the starred ones and the current one); `set_preferences` stars them.
  `add_timeframe` / `remove_timeframe` add and remove a timeframe of your own (7m, 90m, 5h, 4D, 3W, 2M; `set_timeframe`
  takes it like any other), `fold_timeframe_group` folds a group of the picker.
- **Legend:** `set_preferences` `legend_folded` folds the chart legend's indicator rows to a count (the chevron under them; Mac and iPhone).
- **Zoom:** `get_zoom`, `set_zoom` (candle width in points per bar, saved per chart, the same on every timeframe).
- **Scroll:** `pan_chart` (by a number of bars, past the first or last bar into empty space, or back to the latest).
- **Extended-hours price line:** on daily and longer charts, when the quote's newest price is a pre-market,
  after-hours or overnight one, `get_state` shows it as `extended_price` (`{"price", "session", "shown"}`, or null);
  `set_setting` with section `chart`, key `extended_price_line` (true/false; undoable) shows or hides the line.
  `set_setting` with section `chart`, key `event_bubbles` (true/false; undoable) shows or hides the earnings and
  dividend bubbles, as the indicator picker's "Earnings & dividends" does.
- **Drawing:** `set_magnet_mode` (snap points to high, low, open or close; `get_state` shows `magnet_mode`).
- **Crypto feeds:** `list_crypto_feeds`, `set_crypto_feed`, `get_perp_stats` (`describe_symbol` shows the bar sources).
- **Index sources:** `list_index_feeds`, `set_index_feed` (`perp`, `futures`, `cash` or `automatic`) for CFD-style index names
  (NAS100, US500, US30, US2000, JP225, KR200 …); `get_perp_stats` works on an index showing its perpetual. `watchlist_add` takes `after`.
  The same two tools pick a commodity's source (USOIL, UKOIL, NATURALGAS, GOLD, SILVER, COPPER, PLATINUM and their
  front-month futures CL1!, BZ1!, NG1!, GC1!, SI1!, HG1!, PL1!, PA1!, HO1!): `futures` or `perp`.
- **Symbol flags:** `list_flags` (the colors and every flagged symbol), `flag_symbol` (a color: red, blue, green,
  orange, purple, cyan, pink or an added one; `none` removes it), `unflag_all`, `add_flag_color` and
  `remove_flag_color` (colors of your own, up to 12); all undoable.
- **Sync:** `sync_status`, `sync_now`, `set_sync_enabled`, `export_settings`, `import_settings`.
- **Tabs:** `list_tabs`, `new_tab`, `select_tab`, `close_tab`.
- **Charts and windows:** grid layout, active chart, per-chart symbol and timeframe, shared timeframe, sync options,
  windows (open, close, list), watchlist panel.

Every change shows a "Changed by AI agent" note in the window with an Undo button. The agent also has an `undo` tool. `undo_edit` and `redo_edit` step through the app's whole history (the person's changes and the agent's), like ⌘Z and ⇧⌘Z.
The tool list (names, descriptions, parameters) comes from the Rust core's registry (`core/chartizer-ffi/src/control.rs`),
the same on every platform; the Mac app runs the commands that act on its windows and panels itself
(`apps/apple/Sources/Chartizer/Control.swift`, CoreControl.swift) and lets the core run the rest. A new feature needs
its tool in the registry and, where it acts on a shell's own state, the command in each desktop shell.

Every tool (144); a parameter a tool doesn't take is an error that lists the ones it does: `add_compare`, `add_drawing`, `add_flag_color`, `add_indicator`, `add_option_leg`, `add_section`, `add_timeframe`, `apply_preset`, `build_strategy`, `clear_pane_interval`, `close_tab`, `close_window`, `collapse_section`, `create_portfolio`, `create_theme`, `create_watchlist`, `delete_layout`, `delete_portfolio`, `delete_screen`, `delete_strategy`, `delete_theme`, `delete_watchlist`, `describe_symbol`, `disconnect_broker`, `export_settings`, `export_theme`, `flag_symbol`, `fold_timeframe_group`, `get_appearance`, `get_bars`, `get_estimates`, `get_events`, `get_financials`, `get_futures_curve`, `get_greeks`, `get_net_volume`, `get_option_chain`, `get_option_expiries`, `get_payoff`, `get_perp_stats`, `get_portfolio_series`, `get_price_scale`, `get_quotes`, `get_settings`, `get_state`, `get_theme`, `get_time_zone`, `get_timeframes`, `get_visual_order`, `get_volume_profile`, `get_zoom`, `import_settings`, `import_theme`, `list_chart_types`, `list_crypto_feeds`, `list_data_sources`, `list_drawings`, `list_flags`, `list_index_feeds`, `list_indicator_types`, `list_layouts`, `list_panes`, `list_portfolios`, `list_strategies`, `list_strategy_presets`, `list_tabs`, `list_themes`, `list_watchlists`, `list_windows`, `load_layout`, `load_strategy`, `move_indicator_pane`, `move_pane`, `move_watchlist`, `new_tab`, `new_window`, `open_panel`, `open_settings`, `pan_chart`, `redo_edit`, `remove_compare`, `remove_drawing`, `remove_flag_color`, `remove_indicator`, `remove_option_leg`, `remove_section`, `remove_timeframe`, `rename_layout`, `rename_screen`, `rename_section`, `rename_watchlist`, `reset_to_defaults`, `run_screen`, `save_layout`, `save_screen`, `save_strategy`, `screenshot`, `search`, `select_chart`, `select_tab`, `select_watchlist`, `set_appearance`, `set_chart_style`, `set_chart_sync`, `set_chart_type`, `set_crypto_feed`, `set_data_sources`, `set_grid`, `set_index_feed`, `set_magnet_mode`, `set_moving_averages`, `set_option_columns`, `set_option_strikes`, `set_pane_interval`, `set_pane_symbol`, `set_payoff_range`, `set_preferences`, `set_price_scale`, `set_setting`, `set_shared_timeframe`, `set_symbol`, `set_sync_enabled`, `set_theme`, `set_time_zone`, `set_timeframe`, `set_toggles`, `set_visibility`, `set_visual_order`, `set_zoom`, `show_event_card`, `show_watchlist`, `sync_now`, `sync_status`, `undo`, `undo_edit`, `unflag_all`, `update_indicator`, `update_portfolio`, `update_theme`, `watchlist_add`, `watchlist_move_symbol`, `watchlist_remove`.

### On Linux and Windows

The tool list, every argument check and most commands are the core's, shared by the three desktop apps
(`core/chartizer-ffi/src/control.rs`, also reachable as `cz_control` over the C ABI); each shell answers the window
commands itself (`control::SHELL_SUPPORT`). Each change shows a notice with Undo, and `undo` reverts the last one.
On Linux and Windows the window commands cover several windows and window tabs (`new_window`, `new_tab`, numbered
together in the order they opened), and `undo` reverts a window or grid command too.
The core lists every tool the Mac has, with the same names, parameters and descriptions
(core/chartizer-ffi/tests/control_more.rs compares with `tests/fixtures/swift-tools.json`, recorded from the Mac's
list by `RECORD_SWIFT_TOOLS=1 swift test --package-path apps/apple --filter ControlToolsTests`); the CI step "AI
control (MCP)" drives the Linux and Windows apps through them.

## Privacy

- API keys, broker sign-ins and the FRED key are kept only in the operating system's secure store: the Keychain on
  the Mac and iPhone, the Secret Service (GNOME Keyring, KWallet) on Linux, Credential Manager on Windows, an Android
  Keystore key on Android. Never in settings files, sync, exports, AI control or the repository.
- Market data only: Chartizer never calls a broker's order, trade, position or balance endpoints (IBKR's gateway
  needs its account list read first; nothing else of the account is asked).
- AI control is off by default and local to your user account; nothing listens on the network.
- The contact email for SEC is sent to SEC only. It is a setting in `prefs.json`, so it goes with that file into sync
  and settings exports; AI control sees only whether it is set.
- Settings, watchlists and layouts stay on the device unless you turn on sync (your own iCloud Drive or folder).
- A damaged settings file is restored only from your own sync folder, and only while sync is on.

## Settings and files

Every setting has one shipped default, defined in the core (`core/chartizer-core/src/prefs.rs`; on Apple through
`apps/apple/Sources/ChartizerCore/Defaults.swift`). Whatever you change is saved on the device: on the Mac in
`~/Library/Application Support/Chartizer/` (the iPhone in the app's container), on Linux in `~/.config/chartizer/`,
on Windows in `%APPDATA%\Chartizer`, on Android in the app's private storage. The files have the same format
everywhere (Linux, Windows and Android keep `settings.json` as `chart.json`):

- `settings.json`: chart state (timeframe, symbol, indicators, moving averages, chart options, divider position)
- `prefs.json`: app preferences (price flash, starred and added timeframes, column widths, hidden series)
- `layouts.json`: saved chart layouts
- `watchlists.json`: your watchlists
- `strategies.json`: saved option strategies
- `portfolios.json`, `themes.json`: portfolios and custom themes
- `windows.json` (Mac and iPhone) or `grid.json` (Linux, Windows, Android): the windows and chart grids; not synced

A file that can't be read is never written over: Chartizer moves it aside as `<name>-damaged-<date and time>.json`
in the same folder, tells you, and starts from the defaults for that file (or from your sync folder's copy, see
[Sync between devices](#sync-between-devices)). Every file is saved whole (written to a temporary file, then renamed
over the old one), so a crash mid-save leaves the previous version. The same rule runs on all five apps
(`core/chartizer-core/src/userfile.rs`).

Nothing piles up: only the newest damaged copy of each file is kept (an older one is deleted when a new one is set
aside), damaged copies older than 30 days are deleted when the app starts, and so are temporary files a crash left
between writing and renaming (`.<name>.tmp`, in the settings folder, its `.sync-base` and a sync folder the app writes
itself). While any damaged copy is left, Settings → Data Sources (Cache) shows a line such as "1 damaged file kept
aside" with **Remove…**, which deletes them after you confirm. **Clear cache** doesn't touch them, and AI control
can't remove them.

The cache (downloads only) is separate: see [Cache](#cache).

None of this is in the repository. **Settings → Reset to defaults** goes back to the shipped values (watchlists,
drawings and layouts are kept). New features follow the same rule: add the default to the core (`prefs.rs`), save the
user's choice to the local config, never to the repo.

## License

MIT, see [LICENSE](LICENSE). Bundled third-party files (the Windows app's country flags, from flag-icons, MIT) and
their licenses: [THIRD_PARTY.md](THIRD_PARTY.md).
