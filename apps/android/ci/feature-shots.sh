#!/bin/bash
# Pictures of what the Android app lays out itself, to be looked at (an emulator: android.yml, scripts/validate-local.sh):
# menus and sheets opened by debug extras, on demo data.
set -u
APP=io.github.chartizer
OUT=apps/android/shots
# A command in the app's data folder, as the app (its release build has no run-as): a root shell, which the emulator images
# without the Play Store have.
adb root >/dev/null 2>&1 || true; adb wait-for-device
asapp() { timeout 20 adb shell "u=\$(stat -c %u /data/data/$APP); cd /data/data/$APP && $*; s=\$?; chown -R \$u:\$u files 2>/dev/null; restorecon -R files 2>/dev/null; exit \$s"; }
launch() { # tag, extras…: a fresh start (settings cleared, unless KEEP is set)
  local tag=$1; shift
  [[ -n ${KEEP:-} ]] || timeout 30 adb shell pm clear $APP >/dev/null
  timeout 40 adb shell am start -n $APP/.MainActivity --es demo 1 --es ci_ready "$tag" "$@" >/dev/null || echo "  start timed out"
}
shot() { # name, extras…: captured once the app says it has settled (Ci.kt, wait-ready.sh). A launch that stalls on
  # the emulator (now and then the app never gets past its splash screen) is tried once more.
  local name=$1; shift
  local tag="$name-$RANDOM"
  echo "shot $name"
  launch "$tag" "$@"
  if ! bash apps/android/ci/wait-ready.sh "$tag" 30; then
    echo "  launching again"
    timeout 30 adb shell am force-stop $APP
    tag="$name-$RANDOM"
    launch "$tag" "$@"
    bash apps/android/ci/wait-ready.sh "$tag" 45
  fi
  timeout 30 adb exec-out screencap -p > "$OUT/$name.png" || echo "  screencap timed out"
  timeout 30 adb shell am force-stop $APP
}
q() { printf "'%s'" "$1"; } # quoted for the device's shell
OPS='[{"op":"newList","name":"Swing trades","id":"B0000000-0000-4000-8000-000000000001"},{"op":"addSection","name":"Semis"},{"op":"add","symbol":"NVDA","section":"SEMIS"},{"op":"add","symbol":"AMD"},{"op":"add","symbol":"TSM"},{"op":"addSection","name":"Energy"},{"op":"add","symbol":"XOM"},{"op":"add","symbol":"USOIL"}]'
SET='{"studies":[{"id":"A","kind":"Bollinger Bands","params":[20,2],"colorHex":"#7E57C2"},{"id":"B","kind":"RSI","params":[9],"colorHex":"#E91E63","style":{"source":"hl2"}}],"movingAverages":[{"id":"1","kind":"EMA","length":21,"colorHex":"#FF9800"},{"id":"2","kind":"HMA","length":55,"colorHex":"#00897B","width":2},{"id":"3","kind":"SMA","length":200,"colorHex":"#212121"}]}'

# Live charts, light and dark (generated bars only if the network fails).
LIVE=(--es demo "$(q '')" --es demo_fallback 1)
adb shell "cmd uimode night yes"
shot aapl-hourly-dark "${LIVE[@]}" --es symbol AAPL --es interval 1h --es studies VWAP,MACD
adb shell "cmd uimode night no"
shot spy-weekly "${LIVE[@]}" --es symbol SPY --es interval W --es hover 200,250
shot watchlist "${LIVE[@]}" --es tab watchlist
for p in lists row:3 add; do shot "watchlist-${p/:/-}" --es tab watchlist --es popup $p --es watchlist_ops "$(q "$OPS")"; done
for p in studies averages; do shot "settings-$p" --es popup $p --es settings "$(q "$SET")"; done
shot drawings --es draw_demo 1
shot compare --es compare "$(q 'QQQ,IWM,NVDA/AMD')"
shot compare-dialog --es compare "$(q 'QQQ,AAPL/MSFT')" --es popup compare
shot search-toyota --es search toyota
# Dragged dividers (rows 65/35, the top row's cells 60/40) and the shared crosshair across the charts.
shot grid-dragged --es grid 2x2 --es grid_sizes "$(q '0.65,0.35;0.6,0.4;0.5,0.5')" --es interval D --es hover "$(q '100,150')"
shot grid-menu --es popup charts
shot layouts-menu --es popup layouts
shot events-card --es events card
shot financials-eps --es popup financials
shot financials-overview --es popup financials-overview
shot financials-annual --es popup financials-annual
shot financials-estimates --es popup financials-estimates
shot financials-dividends --es popup financials-dividends
shot financials-statements --es popup financials-statements
shot curve-crude --es symbol "$(q 'CL1!')" --es popup curve --es overlays "$(q '1M,1Y')"
shot options-chain --es popup options
shot options-condor --es popup "$(q 'options:Iron Condor')"
shot portfolios --es popup portfolios
shot settings-tab --es tab settings
shot settings-zones --es tab settings --es popup zones
shot theme-editor --es tab settings --es popup theme-edit
shot sync-settings --es tab settings --es popup sync --es sync_demo 1
shot data-sources --es tab settings --es popup data-sources
shot theme-custom-dark --es popup theme-demo --es prefs "$(q '{"appearance":"dark"}')"
# Watchlist tick flash (demo: a forced flash kept lit on SPY's row).
shot tick-flash --es tab watchlist --es flash SPY
# Custom starred timeframes as chips, with the grouped picker open.
shot timeframes-custom --es prefs "$(q '{"tf.favorites":["1m","2h","D","W"]}')" --es popup timeframes
# Inverted scale with the price axis stretched.
shot scale-inverted --es interval D --es scale "$(q 'invert,stretch')"
# Ticker logos: company logos and coin icons from the web (cached by the core), flags, commodity icons, metals, a
# formula's two legs (logo_kind's rule). Network: give the downloads time.
LOGOS='[{"op":"newList","name":"Logos","id":"B0000000-0000-4000-8000-000000000003"},{"op":"add","symbol":"AAPL"},{"op":"add","symbol":"MSFT"},{"op":"add","symbol":"COINBASE:BTCUSD"},{"op":"add","symbol":"US10Y"},{"op":"add","symbol":"NIKKEI"},{"op":"add","symbol":"GC1!"},{"op":"add","symbol":"CL1!"},{"op":"add","symbol":"ZC1!"},{"op":"add","symbol":"VIX"},{"op":"add","symbol":"NVDA/AMD"}]'
shot logos --es tab watchlist --es watchlist_ops "$(q "$LOGOS")"
# Chart style settings: extended-hours shading in a set color and opacity, the sheet open.
shot style-sheet --es popup style --es symbol AAPL --es interval 15m --es prefs "$(q '{"chart.extHoursColor":"#2962FF","chart.extHoursOpacity":30}')"
# Watchlist tab strip (several lists) with the Semis section folded.
shot watchlist-collapsed --es tab watchlist --es watchlist_ops "$(q "$OPS")" --es collapse SEMIS
# Watchlist badges: D (delayed: Tokyo, London) and EOD (FRED) beside the names, a post-market price under AAPL's.
BADGES='[{"op":"newList","name":"Badges","id":"B0000000-0000-4000-8000-000000000004"},{"op":"add","symbol":"AAPL"},{"op":"add","symbol":"7203.T"},{"op":"add","symbol":"VOD.L"},{"op":"add","symbol":"FRED:SOFR"},{"op":"add","symbol":"US10Y"}]'
shot watchlist-badges --es tab watchlist --es watchlist_ops "$(q "$BADGES")" --es ext_demo AAPL
# VWAP anchored to the month with ±1σ and ±2σ bands: its settings (anchor, bands, fill).
VW='{"studies":[{"id":"V","kind":"VWAP","params":[1,2,3],"colorHex":"#2962FF","vw":{"anchor":"M","bands":[true,true,false],"fill":true}}]}'
shot vwap-settings --es interval 1h --es popup studies --es settings "$(q "$VW")"
# Dates with a calendar and quick dates: the portfolio editor's start date.
shot portfolio-date --es popup portfolio-edit
# The drawing tools strip folded to one button (and unfolded in the drawings shot above).
shot drawing-rail-folded --es draw_demo 1 --es rail_folded 1
# An index name's sources: Automatic, Hyperliquid perpetual, CME futures, cash index.
shot index-feed-menu --es symbol NAS100 --es interval 1h --es popup index-feed
# Options: the Columns choice (each side; strikes, All, Greeks above the chain), a saved strategy (Saved
# menu open), and the title's symbol switcher.
shot options-columns --es popup options-columns
shot options-saved --es popup "$(q 'options:Iron Condor|save=Weekly condor')"
shot financials-switcher --es popup financials --es panel_search 1
# A tapped line, volume or pane: selected (drawn stronger) with its Remove / Hide bar; Arrange all, front to back.
shot select-volume --es select_series volume
shot select-pane --es studies RSI --es select_series pane
shot arrange-all --es studies "$(q 'BB,VWAP')" --es popup arrange
# The volume and the moving averages are indicators too: their cards.
shot settings-builtins --es popup studies
# A broker's sign-in that ended (made up): the Reconnect bar, and its row.
shot signin-ended-prompt --es fake_ended etrade
shot signin-ended-settings --es tab settings --es popup data-sources --es fake_ended etrade
# A damaged watchlists.json is kept aside: the line in Settings.
timeout 30 adb shell pm clear $APP >/dev/null
printf '{"version":1,"watchlists":[' > /tmp/damaged-watchlists.json
timeout 30 adb push /tmp/damaged-watchlists.json /data/local/tmp/damaged-watchlists.json >/dev/null && adb shell chmod 644 /data/local/tmp/damaged-watchlists.json
asapp mkdir -p files; asapp cp /data/local/tmp/damaged-watchlists.json files/watchlists.json || echo "  no root on this emulator"
KEEP=1 shot damaged-file --es tab settings --es popup cache
# The drawing tools with the magnet on, and the strategy presets.
shot draw-tools --es popup draw-tools
shot strategy-presets --es popup "$(q 'options:Iron Condor|presets=1')"
# Quiet when nobody can see it: the core's requests (net_log) of a live 1m bitcoin chart in a minute shown, then in a
# minute behind the Home screen.
timeout 30 adb shell pm clear $APP >/dev/null
timeout 40 adb shell am start -n $APP/.MainActivity --es demo "$(q '')" --es net_log 1 --es symbol "$(q 'COINBASE:BTCUSD')" --es interval 1m >/dev/null || true
count() { asapp cat files/net.log 2>/dev/null | wc -l | tr -d ' '; }
sleep 60; a=$(count)
timeout 10 adb shell input keyevent KEYCODE_HOME; sleep 5; b=$(count); sleep 60; c=$(count)
timeout 30 adb shell am force-stop $APP
w=FAIL; (( a > 0 && c - b <= 2 )) && w=PASS
echo "$w quiet in the background: $a requests in a minute shown, $((c - b)) behind Home" | tee "$OUT/checks.txt"
[[ $w == PASS ]]
