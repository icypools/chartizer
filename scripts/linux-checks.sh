#!/bin/bash
# The Linux app's checks: the app driven through AI control (scripts/app-check.py), and pictures of what it lays out
# itself, to be looked at. Run on a Linux machine after ./build.sh linux, from the repository root, with Xvfb (no desktop
# needed: each check starts its own X server):
#   scripts/linux-checks.sh [app|shots|all]     (default all)
# Pictures and checks.txt land in apps/linux/shots/; scratch files (settings folders, caches, sockets) in $CHARTIZER_CHECKS_TMP
# (default: a new folder under /tmp, removed at the end), never in ~/.config. scripts/validate-local.sh runs this in
# the Ubuntu VM; CI runs it only when started by hand (linux.yml, "checks").
# Needs: xvfb, dbus-x11, imagemagick, openbox, xdotool, python3, fonts-inter, fonts-dejavu-core,
# fonts-noto-color-emoji, adwaita-icon-theme, librsvg2-common (scripts/linux-checks.sh deps prints the apt line).
set -uo pipefail
cd "$(dirname "$0")/.."
DEPS="xvfb dbus-x11 imagemagick openbox xdotool python3 fonts-inter fonts-dejavu-core fonts-noto-color-emoji adwaita-icon-theme librsvg2-common"
what=${1:-all}
if [[ $what == deps ]]; then echo "sudo apt-get install -y --no-install-recommends libgtk-4-dev libadwaita-1-dev $DEPS"; exit 0; fi
case $what in app|shots|all) ;; *) echo "usage: scripts/linux-checks.sh [app|shots|all|deps]" >&2; exit 2 ;; esac
missing=()
for c in xvfb-run Xvfb dbus-run-session import openbox xdotool python3; do command -v $c >/dev/null || missing+=($c); done
[[ ${#missing[@]} == 0 ]] || { echo "error: missing ${missing[*]}: $(scripts/linux-checks.sh deps)" >&2; exit 1; }
[[ -x apps/linux/target/release/chartizer && -x core/target/release/chartizer-mcp ]] || { echo "error: build first: ./build.sh linux" >&2; exit 1; }
# Every symbolic icon the app names is in the Adwaita theme here, and gdk-pixbuf can load SVGs (librsvg2-common):
# without it every icon drawn from an SVG shows as "image-missing".
ls /usr/lib/$(uname -m)-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/ | grep -q svg || { echo "error: no SVG loader for gdk-pixbuf (librsvg2-common)" >&2; exit 1; }
missing=$(grep -rhoE '"[a-z0-9-]+-symbolic"' apps/linux/src | tr -d '"' | sort -u | while read -r n; do find /usr/share/icons/Adwaita -name "$n.svg" | grep -q . || echo "$n"; done)
[ -z "$missing" ] || { echo "::error::icons not in Adwaita: $missing"; exit 1; }
# Run in a session of our own, so the cleanup can stop what a timed-out app left behind (a stray
# Xvfb or dbus-daemon keeps an ssh connection open, and the run never returns).
[[ $(ps -o sid= -p $$ | tr -d ' ') == $$ ]] || exec setsid --wait "$0" "$@"
TMPD=${CHARTIZER_CHECKS_TMP:-$(mktemp -d /tmp/chartizer-checks.XXXXXX)}
cleanup() {
  local p; for p in $(pgrep -s $$); do [[ $p == $$ ]] || kill "$p" 2>/dev/null; done
  [[ -n ${CHARTIZER_CHECKS_TMP:-} ]] || rm -rf "$TMPD"
}
trap cleanup EXIT
mkdir -p "$TMPD"
export TMPD
export GSK_RENDERER=cairo GDK_BACKEND=x11 NO_AT_BRIDGE=1 GTK_A11Y=none
# The checks' own settings folder (the screenshots' default one; some checks use one of their own).
export XDG_CONFIG_HOME=$TMPD/config
unset WAYLAND_DISPLAY DISPLAY
# A desktop's session services (gnome-keyring's org.freedesktop.secrets) left out of each check's D-Bus session: under
# dbus-run-session the keyring never starts, and every app that asks for it waited 120 s (CI's runner has none).
mkdir -p "$TMPD/dbus/services" "$TMPD/bin"
for f in /usr/share/dbus-1/services/*.service; do
  [ -e "$f" ] || continue
  grep -qE '^Name=org\.freedesktop\.(secrets|impl\.secrets)$' "$f" || ln -sf "$f" "$TMPD/dbus/services/"
done
cat > "$TMPD/dbus/session.conf" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=$TMPD/dbus</listen>
  <auth>EXTERNAL</auth>
  <servicedir>$TMPD/dbus/services</servicedir>
  <policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>
EOF
real_drs=$(command -v dbus-run-session)
printf '#!/bin/sh\nexec %s --config-file=%s "$@"\n' "$real_drs" "$TMPD/dbus/session.conf" > "$TMPD/bin/dbus-run-session"
chmod +x "$TMPD/bin/dbus-run-session"
export PATH=$TMPD/bin:$PATH
status=0
cd apps/linux

app_check() (
# Live data, AI control on, its own settings folder.
export CHARTIZER_SOCKET=$TMPD/cz/control.sock XDG_CONFIG_HOME=$TMPD/czcfg
CHARTIZER_MCP=1 xvfb-run -a -s "-screen 0 1600x1000x24" dbus-run-session ./target/release/chartizer &
for i in $(seq 60); do test -S "$CHARTIZER_SOCKET" && break; sleep 1; done; sleep 5
timeout 1200 python3 ../../scripts/app-check.py shots/app ../../core/target/release/chartizer-mcp; st=$?
pkill -f target/release/chartizer
# Quiet when nobody can see it: the requests of a live 1m bitcoin chart (CHARTIZER_NET_LOG) in a minute shown, then in a
# minute minimized (xdotool; that needs a window manager).
unset CHARTIZER_SOCKET; export XDG_CONFIG_HOME=$TMPD/czidle
Xvfb :79 -screen 0 1440x900x24 & xv=$!; sleep 1; DISPLAY=:79 openbox & ob=$!; sleep 1
log=$TMPD/net.log; : > "$log"
DISPLAY=:79 CHARTIZER_NET_LOG="$log" CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_INTERVAL=1m dbus-run-session ./target/release/chartizer & app=$!
n() { wc -l < "$log"; }
sleep 60; a=$(n)
DISPLAY=:79 xdotool search --sync --onlyvisible --class chartizer windowminimize %@
sleep 5; b=$(n); sleep 60; c=$(n)
if (( a > 0 && c - b <= 2 )); then w=PASS; else w=FAIL; st=1; fi
echo "$w quiet when minimized: $a requests in a minute shown, $((c - b)) minimized" | tee -a shots/app/checks.txt
kill $app $ob $xv; wait $app
exit $st
)

screenshots() (
set -e
mkdir -p shots
run() { name=$1; shift; env "$@" CHARTIZER_SCREENSHOT=$PWD/shots/$name.png timeout 90 xvfb-run -a -s "-screen 0 1600x1000x24" dbus-run-session ./target/release/chartizer || true; [ -s shots/$name.png ] || echo "::warning::$name.png was not written"; }
run spy-weekly CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=W CHARTIZER_HOVER=700,300
run btc-daily-studies CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_INTERVAL=D CHARTIZER_STUDIES=BB,RSI,MACD
run demo-offline CHARTIZER_DEMO=1 CHARTIZER_STUDIES=BB,RSI
run drawings CHARTIZER_DEMO=1 CHARTIZER_DRAW_DEMO=1 CHARTIZER_HOVER=900,300
run compare CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=D CHARTIZER_COMPARE=QQQ,IWM,NVDA/AMD
run grid-1-2-dark CHARTIZER_GRID="1 / 2" CHARTIZER_DARK=1 CHARTIZER_INTERVAL=D
# Dragged dividers (rows 65/35, each row's cells their own widths) and the shared crosshair across the charts.
run grid-dragged CHARTIZER_GRID=2x2 CHARTIZER_GRID_SIZES="0.65,0.35;0.3,0.7;0.6,0.4" CHARTIZER_INTERVAL=D CHARTIZER_HOVER=250,200
rm -f $XDG_CONFIG_HOME/chartizer/grid.json
run theme-custom-dark CHARTIZER_DEMO=1 CHARTIZER_THEME_DEMO=1 CHARTIZER_STUDIES=BB,RSI CHARTIZER_PREFS='{"appearance":"dark"}'
# A tick flash kept lit in the watchlist.
run tick-flash CHARTIZER_DEMO=1 CHARTIZER_FLASH=AAPL
# A watchlist of its own (in a config folder of its own: it is saved).
listed() { name=$1; list=; for s in $2; do list="$list,{\"op\":\"add\",\"symbol\":\"$s\"}"; done; shift 2
  run $name XDG_CONFIG_HOME=$TMPD/$name-config CHARTIZER_DEMO=1 CHARTIZER_WATCHLIST_OPS="[{\"op\":\"newList\",\"name\":\"Test\",\"id\":\"B0000000-0000-4000-8000-000000000002\"}$list]" "$@"; }
# Logos, the post-market line under the price, D (delayed) / EOD badges.
listed watchlist-badges 'AAPL SPY CL1! GC1! ZCZ26 FRED:SOFR US10Y DE10Y COINBASE:BTCUSD NVDA/AMD' CHARTIZER_DEMO_EXT=AAPL,SPY
run tools-folded CHARTIZER_DEMO=1 CHARTIZER_PREFS='{"draw.railCollapsed":true}'
# The scale capsule: inverted, the axis stretched.
run scale-inverted CHARTIZER_DEMO=1 CHARTIZER_SCALE=invert,stretch
# Menus and popovers are separate surfaces: capture the whole X screen for those.
# The app writes CHARTIZER_READY once its data has loaded and its debug hooks have acted (ci.rs); the
# capture waits for that (60 s at most) instead of a fixed time.
screen() { name=$1; shift; Xvfb :77 -screen 0 ${SCREEN_SIZE:-1440x900}x24 & xv=$!
  for i in $(seq 50); do [ -e /tmp/.X11-unix/X77 ] && break; sleep 0.1; done
  ready=$TMPD/ready-$name; rm -f "$ready"; t0=$SECONDS
  env DISPLAY=:77 CHARTIZER_READY="$ready" "$@" dbus-run-session ./target/release/chartizer & app=$!
  for i in $(seq 600); do [ -e "$ready" ] && break; sleep 0.1; done
  [ -e "$ready" ] && echo "$name: ready after $((SECONDS - t0)) s" || echo "::warning::$name: not ready after 60 s"
  DISPLAY=:77 import -window root shots/$name.png; kill $app $xv || true; wait $xv || true; }
OPS='[{"op":"newList","name":"Swing trades","id":"B0000000-0000-4000-8000-000000000001"},{"op":"addSection","name":"Semis"},{"op":"add","symbol":"NVDA","section":"SEMIS"},{"op":"add","symbol":"AMD"},{"op":"add","symbol":"TSM"},{"op":"addSection","name":"Energy"},{"op":"add","symbol":"XOM"},{"op":"add","symbol":"USOIL"}]'
screen watchlist-lists CHARTIZER_DEMO=1 CHARTIZER_WATCHLIST_OPS="$OPS" CHARTIZER_POPUP=lists
screen watchlist-row-menu CHARTIZER_DEMO=1 CHARTIZER_WATCHLIST_OPS="$OPS" CHARTIZER_POPUP=row:3
screen watchlist-tabs-collapsed CHARTIZER_DEMO=1 CHARTIZER_WATCHLIST_OPS="$OPS" CHARTIZER_PREFS='{"watchlist.collapsed":["B0000000-0000-4000-8000-000000000001|ENERGY"]}'
screen watchlist-add CHARTIZER_DEMO=1 CHARTIZER_WATCHLIST_OPS="$OPS" CHARTIZER_POPUP=add
SET='{"studies":[{"id":"A","kind":"Bollinger Bands","params":[20,2],"colorHex":"#7E57C2"},{"id":"B","kind":"RSI","params":[9],"colorHex":"#E91E63","style":{"source":"hl2"}}],"movingAverages":[{"id":"1","kind":"EMA","length":21,"colorHex":"#FF9800"},{"id":"2","kind":"HMA","length":55,"colorHex":"#00897B","width":2},{"id":"3","kind":"SMA","length":200,"colorHex":"#212121"}]}'
screen settings-studies CHARTIZER_DEMO=1 CHARTIZER_SETTINGS="$SET" CHARTIZER_POPUP=studies
screen settings-averages CHARTIZER_DEMO=1 CHARTIZER_SETTINGS="$SET" CHARTIZER_POPUP=averages
# The moving averages and the volume in the indicator list (Shown, Remove), the volume hidden.
screen settings-builtins CHARTIZER_DEMO=1 CHARTIZER_PREFS='{"chart.hidden":["volume"]}' CHARTIZER_POPUP=studies
# VWAP anchored to the week with ±1σ and ±2σ bands: its settings rows.
VW='{"studies":[{"id":"V","kind":"VWAP","params":[1,2,3],"colorHex":"#2962FF","vw":{"anchor":"W","bands":[true,true,false],"fill":true}}]}'
screen settings-vwap CHARTIZER_DEMO=1 CHARTIZER_INTERVAL=15m CHARTIZER_SETTINGS="$VW" CHARTIZER_POPUP=studies
# VWAP from a date: the From field and its Quick dates menu.
VWD='{"studies":[{"id":"V","kind":"VWAP","params":[1,2,3],"colorHex":"#2962FF","vw":{"anchor":"t:1767225600","bands":[true,false,false],"fill":true}}]}'
screen settings-vwap-date CHARTIZER_DEMO=1 CHARTIZER_INTERVAL=15m CHARTIZER_SETTINGS="$VWD" CHARTIZER_POPUP=studies CHARTIZER_DATE_PRESETS=1
# The chart's right-click menu over the volume (selected, drawn stronger): Visual Order, Arrange All, Remove Volume.
screen chart-menu-volume CHARTIZER_DEMO=1 CHARTIZER_STUDIES=BB CHARTIZER_CHART_MENU=volume
# A click in an indicator pane selects its indicator; the menu there removes it ("Remove RSI").
screen chart-menu-pane CHARTIZER_DEMO=1 CHARTIZER_STUDIES=RSI CHARTIZER_CHART_MENU=pane
screen search-toyota CHARTIZER_DEMO=1 CHARTIZER_SEARCH=toyota
LAY='{"layouts":[{"id":"C0000000-0000-4000-8000-000000000001","name":"Swing","interval":"D","chartStyle":{"type":"Candles"},"studies":[],"movingAverages":[],"hidden":[],"logScale":false,"percentScale":false,"inverted":false,"autoScale":true,"extendedHours":true}],"current":"C0000000-0000-4000-8000-000000000001","includeSymbol":false}'
mkdir -p $XDG_CONFIG_HOME/chartizer && echo "$LAY" > $XDG_CONFIG_HOME/chartizer/layouts.json
screen layouts-menu CHARTIZER_DEMO=1 CHARTIZER_POPUP=layouts
rm $XDG_CONFIG_HOME/chartizer/layouts.json
screen grid-menu CHARTIZER_DEMO=1 CHARTIZER_POPUP=grid
# Custom starred timeframes as chips, and the full picker open.
screen timeframes-custom CHARTIZER_DEMO=1 CHARTIZER_PREFS='{"tf.favorites":["1m","2h","D","W"]}' CHARTIZER_POPUP=timeframes
rm -f $XDG_CONFIG_HOME/chartizer/grid.json
screen events-card CHARTIZER_DEMO=1 CHARTIZER_EVENTS=card
screen prefs CHARTIZER_DEMO=1 CHARTIZER_POPUP=prefs
screen keyboard-shortcuts CHARTIZER_DEMO=1 CHARTIZER_POPUP=shortcuts
# A second window (Ctrl+N), opened from the first and switched to QQQ.
screen two-windows CHARTIZER_DEMO=1 CHARTIZER_NEW_WINDOW=1
# Window tabs (Ctrl+T): a second tab on QQQ, the tab bar above both.
screen window-tabs XDG_CONFIG_HOME=$TMPD/tabs-config CHARTIZER_DEMO=1 CHARTIZER_NEW_WINDOW=tab
screen theme-editor CHARTIZER_DEMO=1 CHARTIZER_THEME_DEMO=1 CHARTIZER_POPUP=theme-edit
screen financials-eps CHARTIZER_DEMO=1 CHARTIZER_POPUP=financials
screen financials-overview CHARTIZER_DEMO=1 CHARTIZER_POPUP=financials CHARTIZER_FIN_TAB=overview
screen financials-annual-dark CHARTIZER_DEMO=1 CHARTIZER_POPUP=financials CHARTIZER_FIN_ANNUAL=1 CHARTIZER_DARK=1
screen financials-estimates CHARTIZER_DEMO=1 CHARTIZER_POPUP=financials CHARTIZER_FIN_TAB=estimates
screen financials-dividends CHARTIZER_DEMO=1 CHARTIZER_POPUP=financials CHARTIZER_FIN_TAB=dividends
screen financials-statements CHARTIZER_DEMO=1 CHARTIZER_POPUP=financials CHARTIZER_FIN_TAB=statements
screen curve-crude CHARTIZER_DEMO=1 CHARTIZER_SYMBOL=CL1! CHARTIZER_POPUP=curve CHARTIZER_CURVE_OVERLAYS=1M,1Y
screen options-chain CHARTIZER_DEMO=1 CHARTIZER_POPUP=options
screen options-columns CHARTIZER_DEMO=1 CHARTIZER_POPUP=options CHARTIZER_OPTIONS_COLUMNS=1
screen options-saved CHARTIZER_DEMO=1 CHARTIZER_POPUP=options CHARTIZER_OPTIONS_PRESET="Iron Condor" CHARTIZER_OPTIONS_SAVE="Condor test"
# The Financials title's symbol switcher open (the current watchlist before typing).
screen financials-switch CHARTIZER_DEMO=1 CHARTIZER_POPUP=financials CHARTIZER_PANEL_SWITCH=1
screen options-condor-dark CHARTIZER_DEMO=1 CHARTIZER_POPUP=options CHARTIZER_OPTIONS_PRESET="Iron Condor" CHARTIZER_DARK=1
screen portfolios CHARTIZER_DEMO=1 CHARTIZER_POPUP=portfolios
# Wider screen: the header (and the Feed button at its end) is wider than 1440 points.
SCREEN_SIZE=1920x1080 screen index-feed-menu CHARTIZER_DEMO=1 CHARTIZER_SYMBOL=NAS100 CHARTIZER_POPUP=feed
screen style-popover CHARTIZER_DEMO=1 CHARTIZER_PREFS='{"chart.extHoursColor":"#2962FF","chart.extHoursOpacity":30}' CHARTIZER_POPUP=style
screen compare-popover CHARTIZER_DEMO=1 CHARTIZER_COMPARE=QQQ,AAPL/MSFT CHARTIZER_POPUP=compare
# Settings sync through a folder: on for this run (not saved), synced once with a temp folder.
screen sync-settings CHARTIZER_DEMO=1 CHARTIZER_SYNC=1 CHARTIZER_SYNC_DIR=$TMPD/czsync CHARTIZER_POPUP=sync
# Settings > Data sources: the brokers, nothing connected (demo mode never reads the keyring).
screen data-sources CHARTIZER_DEMO=1 CHARTIZER_POPUP=data-sources
# A broker's sign-in that ended (made up): the Reconnect bar, and its row.
screen signin-ended-prompt CHARTIZER_DEMO=1 CHARTIZER_FAKE_ENDED=etrade
screen signin-ended-settings CHARTIZER_DEMO=1 CHARTIZER_FAKE_ENDED=etrade CHARTIZER_POPUP=data-sources
# A damaged watchlists.json is kept aside: the line in Settings, its Remove.
mkdir -p $TMPD/damaged/chartizer && echo '{"version":1,"watchlists":[{"id":' > $TMPD/damaged/chartizer/watchlists.json
SCREEN_SIZE=1440x1200 screen damaged-file XDG_CONFIG_HOME=$TMPD/damaged CHARTIZER_DEMO=1 CHARTIZER_POPUP=data-sources
ls -la shots
test -s shots/demo-offline.png
)

# (Not `checks || …`: bash ignores a function's own `set -e` there, and a failed check would pass.)
[[ $what == app || $what == all ]] && { app_check; [[ $? == 0 ]] || { echo "::error::the app check failed"; status=1; }; }
[[ $what == shots || $what == all ]] && { screenshots; [[ $? == 0 ]] || { echo "::error::screenshots failed"; status=1; }; }
[[ $status == 0 ]] && echo "Linux checks passed: apps/linux/shots/" || echo "Linux checks FAILED (apps/linux/shots/ has what ran)"
exit $status
