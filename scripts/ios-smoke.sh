#!/bin/sh
# iOS smoke test: a fresh install on a new, throwaway simulator must start with the shipped defaults
# (prefs.rs, watchlist.rs) and open each tab. Builds the simulator app first unless SKIP_BUILD=1;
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
# With KEEP_SCREENS=<folder>, pictures of what the iPhone app lays out itself too, to be looked at (after the first-run
# check, so they don't change it): each a fresh launch with debug hooks (docs/dev.md), name then KEY=VALUE pairs for the app.
shot() {
  name=$1; shift
  # A subshell exporting each pair: values may hold spaces.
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
  chart() { shot "$@" CHARTIZER_TAB=chart; }
  chart studies CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=1h CHARTIZER_STUDIES=VWAP,VPVR,RSI CHARTIZER_HOVER=200,300
  chart compare CHARTIZER_COMPARE=MSFT,NVDA/AMD
  chart grid-2x2 CHARTIZER_GRID=2x2
  chart scale-inverted CHARTIZER_DO=invert
  chart magnet-tool CHARTIZER_DO=magnet,tool:trend
  chart select-line CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=D CHARTIZER_SELECT=line
  chart earnings-card CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D CHARTIZER_CARD=earnings
  for s in indicators ma style portfolio; do chart "sheet-$s" CHARTIZER_SHEET=$s; done
  chart sheet-study CHARTIZER_STUDIES=RSI CHARTIZER_SHEET=study
  for t in Overview Estimates Dividends Statements; do chart "financials-$t" CHARTIZER_SYMBOL=AAPL CHARTIZER_SHEET=financials CHARTIZER_FIN_TAB=$t; done
  chart options-chain CHARTIZER_SYMBOL=AAPL CHARTIZER_SHEET=options
  chart options-strategy CHARTIZER_SYMBOL=AAPL CHARTIZER_SHEET=options CHARTIZER_OPTIONS_PAGE=strategy CHARTIZER_DO=strategy:iron_condor
  chart curve CHARTIZER_SYMBOL=CL1! CHARTIZER_SHEET=curve
  shot search CHARTIZER_TAB=search CHARTIZER_QUERY=toyota
  for s in chart data sync appearance; do shot "settings-$s" CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=$s; done
  # Dark mode, and a custom theme (from the built-in Paper colors) open in the editor.
  d=$(seed dark 'prefs.json={"appearance":"dark","darkTheme":"midnight"}')
  chart dark CHARTIZER_DATA_DIR="$d"
  th=$(python3 -c 'import json,sys; t={x["id"]: x for x in json.load(open(sys.argv[1]))["themes"]}
l=dict(t["paper"], id="custom-ci-light", name="CI theme"); d=dict(t["paper-dark"], id="custom-ci-dark", name="CI theme")
l["background"]="#FFF8E1"; print(json.dumps([{"id": "custom-ci", "name": "CI theme", "light": l, "dark": d}]))' core/golden/themes.json) || th='[]'
  d=$(seed theme "themes.json=$th")
  chart theme-editor CHARTIZER_SHEET=style CHARTIZER_THEME_EDIT=custom-ci CHARTIZER_DATA_DIR="$d"
  # A broker's sign-in that ended (made up): the Reconnect prompt, and its row.
  d=$(seed ended); chart signin-ended-prompt CHARTIZER_DATA_DIR="$d" CHARTIZER_FAKE_ENDED=etrade
  shot signin-ended-settings CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=data CHARTIZER_DATA_DIR="$d" CHARTIZER_FAKE_ENDED=etrade
  # A damaged watchlists.json is kept aside: the line in Settings.
  d=$(seed damaged 'watchlists.json={"version":1,"watchlists":[')
  shot damaged-file CHARTIZER_TAB=settings CHARTIZER_SETTINGS_PAGE=data CHARTIZER_DATA_DIR="$d"
  # Quiet when nobody can see it: the requests of a live 1m bitcoin chart (CHARTIZER_NET_LOG) in a minute shown, then in a
  # minute behind another app.
  d=$(seed idle)
  n() { wc -l < "$d/net.log" 2>/dev/null || echo 0; }
  WAIT=60 chart idle CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_INTERVAL=1m CHARTIZER_DATA_DIR="$d" CHARTIZER_NET_LOG="$d/net.log"
  a=$(n); xcrun simctl launch "$DEV" com.apple.Preferences >/dev/null 2>&1 || true
  sleep 5; b=$(n); sleep 60; c=$(n)
  if [ "$a" -gt 0 ] && [ $((c - b)) -le 2 ]; then w=PASS; else w=FAIL; status=1; fi
  echo "$w quiet in the background: $a requests in a minute shown, $((c - b)) behind another app"
fi
[ -n "$KEEP_SCREENS" ] && { mkdir -p "$KEEP_SCREENS"; cp "$OUT"/*.png "$KEEP_SCREENS"/; echo "Screens in $KEEP_SCREENS"; }
exit $status
