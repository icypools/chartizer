#!/bin/sh
# iOS smoke test: a fresh install on a new, throwaway simulator must start with the shipped defaults (the same as the
# Mac: Defaults.swift, LocalWatchlists.defaults) and open each tab. Builds the simulator app first unless SKIP_BUILD=1;
# the app is taken from $CHARTIZER_DIST (default dist), where ./build.sh ios sim puts it.
# Usage: scripts/ios-smoke.sh [device type, default "iPhone 18 Pro"]
cd "$(dirname "$0")/.." || exit 1
set -e
[ "$SKIP_BUILD" = 1 ] || ./build.sh ios sim >/dev/null 2>&1 || { echo "FAIL: the iOS simulator app did not build (./build.sh ios sim)"; exit 1; }
APP=${CHARTIZER_DIST:-dist}/Chartizer-iOS-sim.app; BID=io.github.icypools.chartizer
[ -d "$APP" ] || { echo "No $APP"; exit 1; }
RT=$(xcrun simctl list runtimes | grep -o 'com.apple.CoreSimulator.SimRuntime.iOS-[0-9-]*' | tail -1)
DEV=$(xcrun simctl create chartizer-smoke "${1:-iPhone 18 Pro}" "$RT")
OUT=$(mktemp -d)
cleanup() { xcrun simctl shutdown "$DEV" >/dev/null 2>&1 || true; xcrun simctl delete "$DEV" >/dev/null 2>&1 || true; rm -rf "$OUT"; }
trap cleanup EXIT
xcrun simctl boot "$DEV"; xcrun simctl bootstatus "$DEV" -b >/dev/null
xcrun simctl install "$DEV" "$APP"
status=0
for tab in watchlists chart search settings; do
  SIMCTL_CHILD_CHARTIZER_SELFTEST=1 SIMCTL_CHILD_CHARTIZER_TAB=$tab xcrun simctl launch --terminate-running-process "$DEV" "$BID" >/dev/null
  sleep 8
  xcrun simctl io "$DEV" screenshot "$OUT/$tab.png" >/dev/null 2>&1
  pgrep -f "$BID" >/dev/null 2>&1 || true
  [ -s "$OUT/$tab.png" ] || { echo "FAIL: no screen for the $tab tab"; status=1; }
done
DATA=$(xcrun simctl get_app_container "$DEV" "$BID" data)
REPORT="$DATA/Documents/selftest.json"
[ -f "$REPORT" ] || { echo "FAIL: the app wrote no selftest.json (did it crash?)"; exit 1; }
if grep -q '"ok" : true' "$REPORT"; then echo "iOS smoke test: OK (first-run defaults match, 4 tabs open)"
else echo "FAIL: first-run state differs from the shipped defaults:"; cat "$REPORT"; status=1; fi
# With KEEP_SCREENS, the README's features too (after the first-run check, so they don't change it): each a fresh
# launch with debug hooks (CLAUDE.md), name then KEY=VALUE pairs for the app.
shot() {
  name=$1; shift
  # A subshell exporting each pair: values may hold spaces ("Net $ Vol", "unemployment rate").
  ( for kv in "$@"; do export "SIMCTL_CHILD_$kv"; done
    xcrun simctl launch --terminate-running-process "$DEV" "$BID" >/dev/null ) || echo "$name did not launch"
  sleep "${WAIT:-10}"
  xcrun simctl io "$DEV" screenshot "$OUT/$name.png" >/dev/null 2>&1 || echo "no screen for $name"
}
# A data folder of its own inside the app's container (CHARTIZER_DATA_DIR: settings, caches and keychain items there,
# the debug hooks that need a test copy's folder), seeded with the files given as name=JSON.
seed() {
  dir="$DATA/Documents/ci-$1"; shift; mkdir -p "$dir"
  for f in "$@"; do printf '%s' "${f#*=}" > "$dir/${f%%=*}"; done
  echo "$dir"
}
if [ -n "$KEEP_SCREENS" ]; then
  shot type-heikin-ashi CHARTIZER_TAB=chart CHARTIZER_DO=type:heikin
  shot type-baseline CHARTIZER_TAB=chart CHARTIZER_DO=type:baseline
  shot scale-log CHARTIZER_TAB=chart CHARTIZER_DO=log
  shot scale-percent CHARTIZER_TAB=chart CHARTIZER_DO=pct
  shot tf-12m CHARTIZER_TAB=chart CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=12M
  shot aapl-15m CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=15m
  shot btc-chart CHARTIZER_TAB=chart CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_INTERVAL=1h
  shot us500-chart CHARTIZER_TAB=chart CHARTIZER_SYMBOL=US500 CHARTIZER_INTERVAL=1h
  shot compare-formula CHARTIZER_TAB=chart CHARTIZER_COMPARE=MSFT,NVDA/AMD
  shot studies-vwap-rsi CHARTIZER_TAB=chart CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=1h CHARTIZER_STUDIES=VWAP,VPVR,RSI
  shot sheet-indicators CHARTIZER_TAB=chart CHARTIZER_SHEET=indicators
  shot sheet-ma CHARTIZER_TAB=chart CHARTIZER_SHEET=ma
  shot sheet-study CHARTIZER_TAB=chart CHARTIZER_STUDIES=RSI CHARTIZER_SHEET=study
  shot sheet-style CHARTIZER_TAB=chart CHARTIZER_SHEET=style
  shot sheet-financials CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_SHEET=financials
  shot sheet-options-strategy CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_SHEET=options CHARTIZER_OPTIONS_PAGE=strategy CHARTIZER_DO=strategy:iron_condor
  shot sheet-curve CHARTIZER_TAB=chart CHARTIZER_SYMBOL=CL1! CHARTIZER_SHEET=curve
  shot sheet-portfolio CHARTIZER_TAB=chart CHARTIZER_SHEET=portfolio
  shot search-eurusd CHARTIZER_TAB=search CHARTIZER_QUERY=eurusd
  shot search-us10y CHARTIZER_TAB=search CHARTIZER_QUERY=us10y
  shot search-unrate CHARTIZER_TAB=search CHARTIZER_QUERY=unrate
  shot settings-chart CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=chart
  shot settings-data CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=data
  shot settings-sync CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=sync
  shot settings-appearance CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=appearance
  # README claims not seen on the iPhone yet (2026-12-16 validation), named <claim>-<what> (claim -> capture table:
  # apple.yml, iOS smoke test step).
  for t in bars hollow volume step area hlc col high; do shot "c1-type-$t" CHARTIZER_TAB=chart CHARTIZER_DO="type:$t"; done
  shot c2-tf-1m CHARTIZER_TAB=chart CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_INTERVAL=1m
  shot c3-scale-inverted CHARTIZER_TAB=chart CHARTIZER_DO=invert
  shot c3-auto-off CHARTIZER_TAB=chart CHARTIZER_DO=noauto
  shot c4-crosshair CHARTIZER_TAB=chart CHARTIZER_HOVER=200,300
  shot c4-zoomed CHARTIZER_TAB=chart CHARTIZER_DO=zoom:8
  shot c5-grid-2x2 CHARTIZER_TAB=chart CHARTIZER_GRID=2x2
  shot c10-formula-label CHARTIZER_TAB=chart "CHARTIZER_SYMBOL=(NVDA+AMD)/2" CHARTIZER_INTERVAL=D
  shot c10-label-price-pane CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D CHARTIZER_STUDIES=RSI,MACD
  shot i1-rsi-settings-end CHARTIZER_TAB=chart CHARTIZER_STUDIES=RSI CHARTIZER_SHEET=study CHARTIZER_SCROLL=bottom
  shot i4-fixed-period CHARTIZER_TAB=chart CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=D CHARTIZER_STUDIES=VP
  WAIT=15 shot i5-net-volume CHARTIZER_TAB=chart CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_INTERVAL=D "CHARTIZER_STUDIES=Net \$ Vol"
  shot i5-net-volume-settings CHARTIZER_TAB=chart CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_INTERVAL=D "CHARTIZER_STUDIES=Net \$ Vol" CHARTIZER_SHEET=study
  shot s2-perp-funding CHARTIZER_TAB=chart CHARTIZER_SYMBOL=HYPERLIQUID:BTCUSD.P CHARTIZER_INTERVAL=1h
  for ix in US30 US2000 JP225 KR200; do c=s3; case $ix in JP225|KR200) c=s8 ;; esac; shot "$c-$(echo $ix | tr A-Z a-z)" CHARTIZER_TAB=chart CHARTIZER_SYMBOL=$ix CHARTIZER_INTERVAL=1h; done
  for t in Overview Estimates Dividends Statements; do shot "f1-financials-$(echo $t | tr A-Z a-z)" CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_SHEET=financials CHARTIZER_FIN_TAB=$t; done
  shot f2-options-chain CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_SHEET=options
  shot s1-sources CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=data CHARTIZER_SCROLL=bottom
  shot search-unemployment CHARTIZER_TAB=search "CHARTIZER_QUERY=unemployment rate"
  # C13: dark mode with another family; a custom theme (from the built-in Paper colors) open in the editor.
  d=$(seed dark 'prefs.json={"appearance":"dark","darkTheme":"midnight"}')
  shot c13-dark-midnight CHARTIZER_TAB=chart CHARTIZER_DATA_DIR="$d"
  th=$(python3 -c 'import json,sys; t={x["id"]: x for x in json.load(open(sys.argv[1]))["themes"]}
l=dict(t["paper"], id="custom-ci-light", name="CI theme"); d=dict(t["paper-dark"], id="custom-ci-dark", name="CI theme")
l["background"]="#FFF8E1"; print(json.dumps([{"id": "custom-ci", "name": "CI theme", "light": l, "dark": d}]))' core/golden/themes.json) || th='[]'
  d=$(seed theme "themes.json=$th")
  shot c13-theme-editor CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=appearance CHARTIZER_THEME_EDIT=custom-ci CHARTIZER_DATA_DIR="$d"
  # S5: a broker's sign-in ended (a dummy E*TRADE credential, never saved: a test copy's folder): the Reconnect
  # prompt; the freshest quote: a made-up E*TRADE quote newer than Yahoo's wins (label "E*TRADE · after hours · Yahoo
  # history"), an older one loses.
  d=$(seed ended); shot s5-signin-ended-prompt CHARTIZER_TAB=chart CHARTIZER_DATA_DIR="$d" CHARTIZER_FAKE_ENDED=etrade
  shot s5-signin-ended-settings CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=data CHARTIZER_DATA_DIR="$d" CHARTIZER_FAKE_ENDED=etrade
  WAIT=20 shot s5-freshest-broker CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D CHARTIZER_FAKE_FRESH=etrade
  WAIT=20 shot s5-freshest-yahoo CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D CHARTIZER_FAKE_FRESH=etrade:stale
  # S6: the cache (its own folder): charts and AAPL's financials loaded online, then with no network
  # (CHARTIZER_OFFLINE) the financials show the copy kept; the cache line in Settings → Data Sources.
  d=$(seed cache)
  shot s6-cache-fill-chart CHARTIZER_TAB=chart CHARTIZER_SYMBOL=MSFT CHARTIZER_INTERVAL=D CHARTIZER_DATA_DIR="$d"
  WAIT=15 shot s6-cache-online-financials CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_SHEET=financials CHARTIZER_FIN_TAB=Overview CHARTIZER_DATA_DIR="$d"
  shot s6-cache-offline-financials CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_SHEET=financials CHARTIZER_FIN_TAB=Overview CHARTIZER_DATA_DIR="$d" CHARTIZER_OFFLINE=1
  shot s6-cache-size CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=data CHARTIZER_DATA_DIR="$d"
  find "$d/Caches" -type f 2>/dev/null | sed "s|$d/||" | head -40 > "$OUT/s6-cache-files.txt" || true
  # T4: a damaged watchlists.json moved aside (kept, never written over) and the person told.
  d=$(seed damaged 'watchlists.json={"version":1,"watchlists":[')
  shot t4-damaged-kept-aside CHARTIZER_DATA_DIR="$d"
  shot t4-damaged-settings-line CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=data CHARTIZER_DATA_DIR="$d"
  ls -la "$d" > "$OUT/t4-damaged-files.txt" 2>&1 || true
  # Gaps closed with CHARTIZER_DO / CHARTIZER_SELECT / CHARTIZER_CARD (Store.swift, ChartView.swift):
  shot c1-type-line-markers CHARTIZER_TAB=chart "CHARTIZER_DO=type:line with"
  WAIT=12 shot c11-earnings-card CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D CHARTIZER_CARD=earnings
  WAIT=12 shot c11-dividend-card CHARTIZER_TAB=chart CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D CHARTIZER_CARD=dividend
  WAIT=12 shot c12-select-line CHARTIZER_TAB=chart CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=D CHARTIZER_SELECT=line
  # C5: a 2x2 grid whose second chart has its own timeframe (1h while the others follow D).
  WAIT=14 shot c5-grid-own-timeframe CHARTIZER_TAB=chart CHARTIZER_GRID=2x2 CHARTIZER_INTERVAL=D CHARTIZER_DO=cell:1,tf:1h
  # D1: magnet on, the trend line tool picked (the drawing bar shows both).
  shot d1-magnet-tool CHARTIZER_TAB=chart CHARTIZER_DO=magnet,tool:trend
  # P1 / P2: a seeded portfolio (the core's portfolios.json fixture) charted as PF:NAME, and the portfolio sheet.
  d=$(seed pf "portfolios.json=$(cat core/chartizer-core/tests/portfolios_swift.json)")
  WAIT=20 shot p1-pf-chart CHARTIZER_TAB=chart CHARTIZER_SYMBOL=PF:INCOME_GROWTH CHARTIZER_INTERVAL=D CHARTIZER_DATA_DIR="$d"
  shot p2-portfolio-list CHARTIZER_TAB=chart CHARTIZER_SYMBOL=PF:INCOME_GROWTH CHARTIZER_SHEET=portfolio CHARTIZER_DATA_DIR="$d"
  # T1: log and auto off, then Reset to defaults (the chart back to the shipped scale); T2: a change undone, redo
  # offered; T3: sync on with a scratch folder, one pass (the files written there are listed).
  d=$(seed reset); shot t1-reset-defaults CHARTIZER_TAB=chart CHARTIZER_DATA_DIR="$d" CHARTIZER_DO=log,noauto,reset
  shot t2-undo-redo CHARTIZER_TAB=chart CHARTIZER_DO=redo
  d=$(seed sync); mkdir -p "$d/folder"
  shot t3-sync-pass CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=sync CHARTIZER_DATA_DIR="$d" CHARTIZER_SYNC_DIR="$d/folder" CHARTIZER_DO=sync
  ls -la "$d/folder" > "$OUT/t3-sync-folder.txt" 2>&1 || true
  # S7: quiet when idle: requests logged (CHARTIZER_NET_LOG, a line per request) over 60 s on the chart, then over
  # 60 s with the app in the background (Home): the second count should be 0 or near it.
  d=$(seed idle)
  WAIT=20 shot s7-idle-chart CHARTIZER_TAB=chart CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_INTERVAL=1m CHARTIZER_DATA_DIR="$d" CHARTIZER_NET_LOG="$d/net.log"
  sleep 40; a=$(wc -l < "$d/net.log" 2>/dev/null || echo 0)
  xcrun simctl launch "$DEV" com.apple.Preferences >/dev/null 2>&1 || true
  sleep 5; b=$(wc -l < "$d/net.log" 2>/dev/null || echo 0); sleep 60; c=$(wc -l < "$d/net.log" 2>/dev/null || echo 0)
  printf 'requests in the first 60 s on the chart: %s\nin the 60 s after 5 s in the background: %s\n' "$a" $((c - b)) > "$OUT/s7-idle-requests.txt"
  tail -20 "$d/net.log" >> "$OUT/s7-idle-requests.txt" 2>/dev/null || true
fi
[ -n "$KEEP_SCREENS" ] && { mkdir -p "$KEEP_SCREENS"; cp "$OUT"/*.png "$KEEP_SCREENS"/; cp "$OUT"/*.txt "$KEEP_SCREENS"/ 2>/dev/null || true; echo "Screens in $KEEP_SCREENS"; }
exit $status
