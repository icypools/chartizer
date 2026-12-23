#!/bin/bash
# Feature screenshots on the CI emulator (android.yml): menus and sheets opened by debug extras, on demo data.
set -u
APP=io.github.chartizer
OUT=apps/android/shots
# A command in the app's data folder, as the app (its release build has no run-as): a root shell, which the emulator images
# without the Play Store have.
adb root >/dev/null 2>&1 || true; adb wait-for-device
asapp() { timeout 20 adb shell "u=\$(stat -c %u /data/data/$APP); cd /data/data/$APP && $*; s=\$?; chown -R \$u:\$u files 2>/dev/null; restorecon -R files 2>/dev/null; exit \$s"; }
launch() { # tag, extras…: a fresh start (settings cleared)
  local tag=$1; shift
  timeout 30 adb shell pm clear $APP >/dev/null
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
keep() { # name, extras…: like shot, but the app's data from the shots before stays (no pm clear): its cache, settings
  local name=$1; shift
  local tag="$name-$RANDOM"
  echo "shot $name (data kept)"
  timeout 40 adb shell am start -n $APP/.MainActivity --es demo 1 --es ci_ready "$tag" "$@" >/dev/null || echo "  start timed out"
  bash apps/android/ci/wait-ready.sh "$tag" 45 || true
  timeout 30 adb exec-out screencap -p > "$OUT/$name.png" || echo "  screencap timed out"
  timeout 30 adb shell am force-stop $APP
}

OPS='[{"op":"newList","name":"Swing trades","id":"B0000000-0000-4000-8000-000000000001"},{"op":"addSection","name":"Semis"},{"op":"add","symbol":"NVDA","section":"SEMIS"},{"op":"add","symbol":"AMD"},{"op":"add","symbol":"TSM"},{"op":"addSection","name":"Energy"},{"op":"add","symbol":"XOM"},{"op":"add","symbol":"USOIL"}]'
SET='{"studies":[{"id":"A","kind":"Bollinger Bands","params":[20,2],"colorHex":"#7E57C2"},{"id":"B","kind":"RSI","params":[9],"colorHex":"#E91E63","style":{"source":"hl2"}}],"movingAverages":[{"id":"1","kind":"EMA","length":21,"colorHex":"#FF9800"},{"id":"2","kind":"HMA","length":55,"colorHex":"#00897B","width":2},{"id":"3","kind":"SMA","length":200,"colorHex":"#212121"}]}'

adb shell "cmd uimode night no"
for p in lists row:3 add; do shot "watchlist-${p/:/-}" --es tab watchlist --es popup $p --es watchlist_ops "$(q "$OPS")"; done
for p in studies averages; do shot "settings-$p" --es popup $p --es settings "$(q "$SET")"; done
shot drawings --es draw_demo 1
adb shell "cmd uimode night yes"
shot drawings-dark --es draw_demo 1
adb shell "cmd uimode night no"
shot compare --es compare "$(q 'QQQ,IWM,NVDA/AMD')"
shot compare-dialog --es compare "$(q 'QQQ,AAPL/MSFT')" --es popup compare
shot search-toyota --es search toyota
shot grid-2x2 --es grid 2x2 --es interval D
# Dragged dividers (rows 65/35, the top row's cells 60/40) and the shared crosshair across the charts.
shot grid-dragged --es grid 2x2 --es grid_sizes "$(q '0.65,0.35;0.6,0.4;0.5,0.5')" --es interval D --es hover "$(q '100,150')"
# Crypto from Kraken, Binance and OKX (public market data: demo off, generated bars only if the network fails).
shot kraken-btc --es demo "$(q '')" --es demo_fallback 1 --es symbol "$(q 'KRAKEN:BTCUSD')" --es interval 4h
shot binance-btc --es demo "$(q '')" --es demo_fallback 1 --es symbol "$(q 'BINANCE:BTCUSDT')" --es interval 1h
shot okx-btc --es demo "$(q '')" --es demo_fallback 1 --es symbol "$(q 'OKX:BTCUSDT')" --es interval D
shot search-btc-venues --es search btc
shot grid-menu --es popup charts
shot layouts-menu --es popup layouts
shot events-card --es events card
shot extended-line --es symbol AAPL --es interval D --es ext_line 1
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
shot theme-midnight --es prefs "$(q '{"appearance":"dark","darkTheme":"midnight","chart.timeZone":"Asia/Tokyo"}')"
# Watchlist tick flash (demo: a forced flash kept lit on SPY's row), futures names under the tickers.
shot tick-flash --es tab watchlist --es flash SPY
FUT='[{"op":"newList","name":"Futures","id":"B0000000-0000-4000-8000-000000000002"},{"op":"add","symbol":"ZC1!"},{"op":"add","symbol":"ZCZ26"},{"op":"add","symbol":"CL2!"},{"op":"add","symbol":"ES1!"},{"op":"add","symbol":"GC1!"},{"op":"add","symbol":"SPY"}]'
shot futures-names --es tab watchlist --es watchlist_ops "$(q "$FUT")"
# Custom starred timeframes as chips, with the grouped picker open.
shot timeframes-custom --es prefs "$(q '{"tf.favorites":["1m","2h","D","W"]}')" --es popup timeframes
# Inverted scale with the price axis stretched.
shot scale-inverted --es interval D --es scale "$(q 'invert,stretch')"
# Volume profiles (visible range and fixed period) and net dollar volume (public market data; generated bars on failure).
shot volume-profile --es demo "$(q '')" --es demo_fallback 1 --es symbol SPY --es interval D --es studies "$(q 'VPVR,VP')"
shot net-volume --es demo "$(q '')" --es demo_fallback 1 --es symbol "$(q 'COINBASE:BTCUSD')" --es interval D --es studies "$(q 'Net $ Vol')"
# Ticker logos: company logos and coin icons from the web (cached by the core), flags, commodity icons, metals, a
# formula's two legs (logo_kind's rule). Network: give the downloads time.
LOGOS='[{"op":"newList","name":"Logos","id":"B0000000-0000-4000-8000-000000000003"},{"op":"add","symbol":"AAPL"},{"op":"add","symbol":"MSFT"},{"op":"add","symbol":"COINBASE:BTCUSD"},{"op":"add","symbol":"US10Y"},{"op":"add","symbol":"NIKKEI"},{"op":"add","symbol":"GC1!"},{"op":"add","symbol":"CL1!"},{"op":"add","symbol":"ZC1!"},{"op":"add","symbol":"VIX"},{"op":"add","symbol":"NVDA/AMD"}]'
shot logos --es tab watchlist --es watchlist_ops "$(q "$LOGOS")"
shot financials-logo --es popup financials --es symbol AAPL
# Chart style settings: extended-hours shading in a set color and opacity, the sheet open.
shot style-sheet --es popup style --es symbol AAPL --es interval 15m --es prefs "$(q '{"chart.extHoursColor":"#2962FF","chart.extHoursOpacity":30}')"
shot ext-hours --es symbol AAPL --es interval 15m --es prefs "$(q '{"chart.extHoursColor":"#2962FF","chart.extHoursOpacity":30}')"
# Watchlist tab strip (several lists) with the Semis section folded.
shot watchlist-collapsed --es tab watchlist --es watchlist_ops "$(q "$OPS")" --es collapse SEMIS
# Watchlist badges: D (delayed: Tokyo, London) and EOD (FRED) beside the names, a post-market price under AAPL's.
BADGES='[{"op":"newList","name":"Badges","id":"B0000000-0000-4000-8000-000000000004"},{"op":"add","symbol":"AAPL"},{"op":"add","symbol":"7203.T"},{"op":"add","symbol":"VOD.L"},{"op":"add","symbol":"FRED:SOFR"},{"op":"add","symbol":"US10Y"}]'
shot watchlist-badges --es tab watchlist --es watchlist_ops "$(q "$BADGES")" --es ext_demo AAPL
# The same rows with live quotes (demo off): 7203.T, VOD.L and US10Y each with a price.
shot watchlist-badges-live --es demo "$(q '')" --es tab watchlist --es watchlist_ops "$(q "$BADGES")"
# Chart style saved with the chart's settings: an area chart with a thick pink line and a heavy fill; thin bars.
shot style-area --es interval D --es settings "$(q '{"chartStyle":{"type":"Area","areaOpacity":0.5,"lineWidth":3,"lineColor":"#E91E63"}}')"
shot style-thin-candles --es interval D --es settings "$(q '{"chartStyle":{"type":"Candles","thickness":0.25,"monoBars":false,"upBody":"#2962FF","downBody":"#FF9800"}}')"
# Settings export / import (the buttons' core calls, debug hook settings_io): the outcome in the Sync section, then
# the imported watchlist in the tab strip.
shot settings-file --es tab settings --es popup sync --es settings_io 1
shot settings-file-imported --es tab watchlist --es settings_io 1
# Zoom remembered as a candle width: a saved 18-point width shown on a daily and on an hourly chart alike.
shot zoom-daily --es interval D --es settings "$(q '{"zoom":{"*|w":18}}')"
shot zoom-hourly --es interval 1h --es settings "$(q '{"zoom":{"*|w":18}}')"
# Indicator pane axis stretch: RSI's pane squeezed by a drag on its axis (saved with the indicator), MACD's untouched.
shot pane-unstretched --es interval D --es studies "$(q 'RSI,MACD')"
shot pane-stretch --es interval D --es studies "$(q 'RSI,MACD')" --es pane_drag 90
# VWAP anchored to the month with ±1σ and ±2σ bands, and its settings (anchor, bands, fill).
VW='{"studies":[{"id":"V","kind":"VWAP","params":[1,2,3],"colorHex":"#2962FF","vw":{"anchor":"M","bands":[true,true,false],"fill":true}}]}'
shot vwap-month-bands --es interval 1h --es settings "$(q "$VW")"
shot vwap-settings --es interval 1h --es popup studies --es settings "$(q "$VW")"
# Dates with a calendar and quick dates: the portfolio editor's start date.
shot portfolio-date --es popup portfolio-edit
# The drawing tools strip folded to one button (and unfolded in the drawings shot above).
shot drawing-rail-folded --es draw_demo 1 --es rail_folded 1
# A perpetual's funding and open interest in the source label; an index name's source (and its menu: Automatic,
# Hyperliquid perpetual, CME futures, cash index); NAS100 picked from the perpetual shows its funding line.
shot perp-funding --es symbol "$(q 'HYPERLIQUID:BTCUSD.P')" --es interval 1h
shot index-feed --es symbol NAS100 --es interval 1h
shot index-feed-menu --es symbol NAS100 --es interval 1h --es popup index-feed
shot index-feed-perp --es symbol NAS100 --es interval 1h --es index_feed perp
# Options: the Columns choice (each side; strikes, All, Greeks above the chain), a chain with the chosen columns,
# a saved strategy (Saved menu open), the payoff zoomed in, and the title's symbol switcher.
shot options-columns --es popup options-columns
shot options-chain-columns --es popup options --es raw_prefs "$(q '{"options.columns.phone":["iv","delta","bid","ask"],"options.strikes":6}')"
shot options-saved --es popup "$(q 'options:Iron Condor|save=Weekly condor')"
shot options-payoff-zoom --es popup "$(q 'options:Bull Call Spread|zoom=0.4')"
shot financials-switcher --es popup financials --es panel_search 1
# A tapped line, volume or pane: selected (drawn stronger) with its Remove / Hide bar; Arrange all, front to back.
shot select-volume --es select_series volume
shot select-pane --es studies RSI --es select_series pane
shot arrange-all --es studies "$(q 'BB,VWAP')" --es popup arrange
# Undo / redo of your own changes: an indicator removed, the menu with Undo; and undone (the indicator back, Redo on).
shot undo-menu --es studies "$(q 'RSI,MACD')" --es popup undo
adb logcat -c
shot undone --es studies "$(q 'RSI,MACD')" --es popup undone
adb logcat -d -s Chartizer > "$OUT/logcat-undone.txt" || true
# Menus mark the current choice with a checkmark: the chart type, a crypto Feed menu, the layouts.
shot menu-type-check --es popup type-menu
shot menu-layouts-check --es popup layouts
# The chart style sheet once the app is up (the first shot can catch the launch screen).
shot style-sheet-full --es popup style
# README features: two more chart types, log and percent scale, the 12-month timeframe, the time axis in another
# zone with the emulator's own as a second row (intraday), another index name's sources and the search across FX,
# bonds and economic data.
shot type-heikin-ashi --es interval D --es settings "$(q '{"chartStyle":{"type":"Heikin-Ashi"}}')"
shot type-baseline --es interval D --es settings "$(q '{"chartStyle":{"type":"Baseline"}}')"
shot scale-log --es interval D --es scale log
shot scale-percent --es interval D --es scale percent
shot tf-12m --es symbol SPY --es interval 12M
shot tz-tokyo-15m --es symbol AAPL --es interval 15m --es prefs "$(q '{"chart.timeZone":"Asia/Tokyo","chart.showLocalTime":true}')"
shot index-feed-menu-us500 --es symbol US500 --es interval 1h --es popup index-feed
shot search-eurusd --es search eurusd
shot search-us10y --es search us10y
shot search-unrate --es search unrate
# The volume and the moving averages are indicators: their cards in the indicator settings (Shown, Remove); then
# removed, the price takes the volume's band. Last: these shots save the chart without them.
shot settings-builtins --es popup studies
shot volume-removed --es interval D --es studies "$(q '-Vol,RSI')"
shot volume-and-averages-removed --es interval D --es studies "$(q '-Vol,-MA')"
# README claims not seen yet (2026-12-16 validation), named <claim>-<what> (claim -> capture table: android.yml).
LIVE=(--es demo "$(q '')" --es demo_fallback 1)
# C2: a 1-minute chart; C3: auto scale off with the price axis stretched; C7: the own zone's second row on live bars.
shot c2-tf-1m "${LIVE[@]}" --es symbol "$(q 'COINBASE:BTCUSD')" --es interval 1m
shot c3-stretch-auto-off --es interval D --es scale "$(q 'noauto,stretch')"
shot c7-tz-tokyo-live "${LIVE[@]}" --es symbol AAPL --es interval 15m --es prefs "$(q '{"chart.timeZone":"Asia/Tokyo","chart.showLocalTime":true}')"
# C10: the source label on a formula chart and on the price pane under indicator panes.
shot c10-formula-label "${LIVE[@]}" --es symbol "$(q '(NVDA+AMD)/2')" --es interval D
shot c10-label-price-pane "${LIVE[@]}" --es symbol AAPL --es interval D --es studies "$(q 'RSI,MACD')"
# C12: a moving average's line selected (as a tap on it does): its Remove / Hide bar.
shot c12-select-line --es interval D --es settings "$(q "$SET")" --es select_series "$(q 'ma:1')"
# C13: a light theme from another family.
shot c13-light-solar --es prefs "$(q '{"appearance":"light","lightTheme":"solar"}')"
# I2: the eight moving-average types, on the chart and in their settings.
MA8='{"movingAverages":[{"id":"1","kind":"SMA","length":10,"colorHex":"#2962FF"},{"id":"2","kind":"EMA","length":20,"colorHex":"#FF9800"},{"id":"3","kind":"WMA","length":30,"colorHex":"#E91E63"},{"id":"4","kind":"HMA","length":40,"colorHex":"#00897B"},{"id":"5","kind":"VWMA","length":50,"colorHex":"#7E57C2"},{"id":"6","kind":"SMMA","length":60,"colorHex":"#795548"},{"id":"7","kind":"DEMA","length":70,"colorHex":"#43A047"},{"id":"8","kind":"TEMA","length":80,"colorHex":"#F44336"}]}'
shot i2-ma-8-types --es interval D --es settings "$(q "$MA8")"
shot i2-ma-8-settings --es interval D --es settings "$(q "$MA8")" --es popup averages
# I4: a fixed-period profile alone; I5: net dollar volume's settings (venues, wash-trading filter).
shot i4-fixed-period "${LIVE[@]}" --es symbol SPY --es interval D --es studies VP
shot i5-net-volume-settings "${LIVE[@]}" --es symbol "$(q 'COINBASE:BTCUSD')" --es interval D --es studies "$(q 'Net $ Vol')" --es popup studies
# I6: a saved default for RSI (Length 21, pink; prefs.json "indicator.defaults" in the Mac's encoding, written by
# raw_prefs): a new RSI starts from it, and its card shows Save as my default and Reset (to my default / to shipped).
I6='{"indicator.defaults":{"RSI":"{\"colorHex\":\"#E91E63\",\"id\":\"D0000000-0000-4000-8000-000000000001\",\"kind\":\"RSI\",\"params\":[21]}"}}'
shot i6-save-default --es interval D --es raw_prefs "$(q "$I6")" --es studies RSI --es popup studies
shot i6-default-on-chart --es interval D --es raw_prefs "$(q "$I6")" --es studies RSI
# S1: Deribit (DVOL); S3 / S8: index names and their markets; P1: a portfolio charted as PF:NAME.
shot s1-deribit-dvol "${LIVE[@]}" --es symbol DVOL --es interval D
for ix in US30 US2000 JP225 KR200; do
  c=S3; [ "$ix" = JP225 ] || [ "$ix" = KR200 ] && c=S8
  shot "$(echo $c | tr A-Z a-z)-${ix,,}-feeds" "${LIVE[@]}" --es symbol $ix --es interval 1h --es popup index-feed
done
shot p1-pf-chart "${LIVE[@]}" --es symbol "$(q 'PF:SIXTY_FORTY')" --es interval D
# S5: a broker's sign-in ended (a dummy E*TRADE credential, never stored): the Reconnect bar and Settings; the
# freshest quote: a made-up E*TRADE quote newer than Yahoo's wins ("E*TRADE · after hours · Yahoo history"), an older one loses.
shot s5-signin-ended-prompt --es fake_ended etrade
shot s5-signin-ended-settings --es tab settings --es popup data-sources --es fake_ended etrade
shot s5-freshest-broker --es demo "$(q '')" --es symbol AAPL --es interval D --es fake_fresh etrade
shot s5-freshest-yahoo --es demo "$(q '')" --es symbol AAPL --es interval D --es fake_fresh "$(q 'etrade:stale')"
# S6: the cache, data kept between these: live charts and AAPL's financials fill it; then with no network the
# financials show the copy kept; then Data Sources' cache line (read when it opens) is no longer "0 KB".
shot s6-cache-fill-aapl --es demo "$(q '')" --es symbol AAPL --es interval D
keep s6-cache-fill-msft --es demo "$(q '')" --es symbol MSFT --es interval D
keep s6-cache-fill-btc --es demo "$(q '')" --es symbol "$(q 'COINBASE:BTCUSD')" --es interval 1h
keep s6-cache-online-financials --es demo "$(q '')" --es symbol AAPL --es popup financials-overview
keep s6-cache-offline-financials --es demo "$(q '')" --es offline 1 --es symbol AAPL --es popup financials-overview
keep s6-cache-size --es demo "$(q '')" --es tab settings --es popup cache
# T4: a damaged watchlists.json moved aside (kept, never written over) and the person told.
timeout 30 adb shell pm clear $APP >/dev/null
printf '{"version":1,"watchlists":[' > /tmp/damaged-watchlists.json
timeout 30 adb push /tmp/damaged-watchlists.json /data/local/tmp/damaged-watchlists.json >/dev/null && adb shell chmod 644 /data/local/tmp/damaged-watchlists.json
asapp mkdir -p files; asapp cp /data/local/tmp/damaged-watchlists.json files/watchlists.json || echo "  no root on this emulator"
keep t4-damaged-kept-aside --es tab watchlist
keep t4-damaged-settings-line --es tab settings --es popup cache
asapp ls -la files > "$OUT/t4-damaged-files.txt" 2>&1 || true
# Bugs under repair, so the next run shows them fixed: QQQ's logo in a light watchlist, the 12M chart's dividend
# bubbles on live bars, FRED search, the grid legend (grid-2x2), 7203.T / VOD.L / US10Y prices (watchlist-badges-live).
QQQ='[{"op":"newList","name":"Logos light","id":"B0000000-0000-4000-8000-000000000006"},{"op":"add","symbol":"QQQ"},{"op":"add","symbol":"SPY"},{"op":"add","symbol":"IWM"}]'
shot qqq-logo-light --es demo "$(q '')" --es tab watchlist --es watchlist_ops "$(q "$QQQ")" --es prefs "$(q '{"appearance":"light"}')"
shot tf-12m-live "${LIVE[@]}" --es symbol SPY --es interval 12M
shot search-unemployment --es demo "$(q '')" --es search "$(q 'unemployment rate')"
# Gaps closed with small extras (MainActivity.kt, Drawing.kt, Options.kt): C4 pan (pan=<points>: older bars in view);
# C5 a 2x2 grid whose second chart has its own timeframe (cell_tf); C11 the latest dividend's card; D1 the drawing
# tools with magnet on and the other tools listed (popup=draw-tools); I1 an indicator's levels in its settings; F3 the
# strategy presets menu (the count in the log: strategy-presets.txt).
shot c4-panned --es interval D --es pan 400
shot c5-grid-own-timeframe --es interval D --es grid 2x2 --es cell_tf "1:1h"
shot c11-dividend-card "${LIVE[@]}" --es symbol AAPL --es interval D --es events card-dividend
shot d1-magnet-11-tools --es popup draw-tools
shot i1-levels-edit --es studies RSI --es popup studies
timeout 10 adb logcat -c || true
shot f3-strategy-presets --es popup "$(q 'options:Iron Condor|presets=1')"
timeout 10 adb logcat -d -s Chartizer:I | grep 'strategy presets' > "$OUT/f3-strategy-presets.txt" || true
# S7: quiet when idle. A live 1m BTC chart with the core's request log on (net_log): requests in 60 s in front, then
# in 60 s after Home (the app in the background), counted from files/net.log; the second should be 0 or near it.
timeout 30 adb shell pm clear $APP >/dev/null
timeout 40 adb shell am start -n $APP/.MainActivity --es demo "$(q '')" --es net_log 1 --es symbol "$(q 'COINBASE:BTCUSD')" --es interval 1m >/dev/null || true
count() { asapp cat files/net.log 2>/dev/null | wc -l | tr -d ' '; }
sleep 60; a=$(count)
timeout 30 adb exec-out screencap -p > "$OUT/s7-idle-chart.png" || true
timeout 10 adb shell input keyevent KEYCODE_HOME; sleep 5; b=$(count); sleep 60; c=$(count)
{ echo "requests in the first 60 s on the chart: $a"; echo "in the 60 s after 5 s in the background: $((c - b))"
  asapp cat files/net.log 2>/dev/null | tail -20; } > "$OUT/s7-idle-requests.txt"
timeout 30 adb shell am force-stop $APP
