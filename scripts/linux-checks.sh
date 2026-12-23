#!/bin/bash
# The Linux app's checks, the ones CI ran on every push before (.github/workflows/linux.yml): AI control through the
# MCP bridge, the screenshots, the README claims. Run on a Linux machine after ./build.sh linux, from the repository
# root, with Xvfb (no desktop needed: each check starts its own X server):
#   scripts/linux-checks.sh [mcp|shots|claims|all]     (default all)
# Shots and claims land in apps/linux/shots/; scratch files (settings folders, caches, sockets) in $CHARTIZER_CHECKS_TMP
# (default: a new folder under /tmp, removed at the end), never in ~/.config. scripts/validate-local.sh runs this in
# the Ubuntu VM; CI runs it only when started by hand (linux.yml, "checks").
# Needs: xvfb, dbus-x11, imagemagick, openbox, xdotool, python3, fonts-inter, fonts-dejavu-core,
# fonts-noto-color-emoji, adwaita-icon-theme, librsvg2-common (scripts/linux-checks.sh deps prints the apt line).
set -uo pipefail
cd "$(dirname "$0")/.."
DEPS="xvfb dbus-x11 imagemagick openbox xdotool python3 fonts-inter fonts-dejavu-core fonts-noto-color-emoji adwaita-icon-theme librsvg2-common"
what=${1:-all}
if [[ $what == deps ]]; then echo "sudo apt-get install -y --no-install-recommends libgtk-4-dev libadwaita-1-dev $DEPS"; exit 0; fi
case $what in mcp|shots|claims|all) ;; *) echo "usage: scripts/linux-checks.sh [mcp|shots|claims|all|deps]" >&2; exit 2 ;; esac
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

mcp_checks() (
set -e
trap 'pkill -f target/release/chartizer || true' EXIT
# The app with AI control on (demo data, its own settings folder), driven through the bridge.
export CHARTIZER_SOCKET=$TMPD/cz/control.sock XDG_CONFIG_HOME=$TMPD/czcfg
CHARTIZER_DEMO=1 CHARTIZER_MCP=1 xvfb-run -a -s "-screen 0 1600x1000x24" dbus-run-session ./target/release/chartizer &
for i in $(seq 60); do test -S "$CHARTIZER_SOCKET" && break; sleep 1; done
test -S "$CHARTIZER_SOCKET"
test "$(stat -c %a "$CHARTIZER_SOCKET")" = 600
sleep 3
call() { printf '{"jsonrpc":"2.0","id":%s,"method":"tools/call","params":{"name":"%s","arguments":%s}}\n' "$1" "$2" "$3"; }
{ printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
  call 3 set_symbol '{"symbol":"AAPL"}'; call 4 add_indicator '{"name":"RSI","params":{"Length":9}}'; call 5 get_state '{}'
  call 6 watchlist_add '{"symbol":"INTC"}'; call 7 get_bars '{"count":5}'; call 8 undo '{}'; call 9 undo '{}'; call 10 get_state '{}'
  call 11 screenshot '{}'
  call 12 get_timeframes '{}'; call 13 set_price_scale '{"stretch":1.5}'; call 14 get_price_scale '{}'
  call 15 describe_symbol '{"symbol":"ZCZ26"}'; call 16 set_grid '{"rows":1,"cols":2}'
  call 17 set_pane_interval '{"chart":2,"timeframe":"1h"}'; call 18 set_shared_timeframe '{"timeframe":"W"}'
  call 19 clear_pane_interval '{}'; call 20 set_pane_symbol '{"chart":2,"symbol":"MSFT"}'; call 21 show_watchlist '{"shown":false}'
  call 22 list_tabs '{}'; call 23 new_tab '{}'; call 24 open_settings '{"section":"sync"}'; call 25 open_settings '{"close":true}'
  call 26 open_panel '{"panel":"search","query":"spy"}'; call 27 open_panel '{"panel":"none"}'
  call 28 show_event_card '{"type":"next_earnings"}'; call 29 list_windows '{}'; call 30 select_tab '{"window":1}'
  call 31 close_window '{"window":2}'
  call 32 set_preferences '{"extended_hours_color":"#2962FF","extended_hours_opacity":25}'
  call 33 show_watchlist '{"shown":true}'; call 34 collapse_section '{"name":"stocks","collapsed":true}'; call 35 screenshot '{}'
  call 36 export_settings "{\"path\":\"$TMPD/cz-export.json\"}"; call 37 import_settings "{\"path\":\"$TMPD/cz-export.json\"}"
  call 38 set_chart_style '{"style":{"thickness":0.3,"upBody":"#26A69A"}}'
  call 39 list_index_feeds '{"symbol":"NAS100"}'; call 40 set_index_feed '{"symbol":"NAS100","feed":"cash"}'
  call 41 get_perp_stats '{"symbol":"HYPERLIQUID:BTCUSD.P"}'; call 42 set_index_feed '{"symbol":"NAS100","feed":"automatic"}'
  sleep 3; call 43 set_zoom '{"width":12}'; sleep 1; call 44 set_timeframe '{"timeframe":"1h"}'; sleep 3; call 45 get_zoom '{}'
  call 46 set_preferences '{"drawing_tools_folded":true}'; sleep 1; call 47 screenshot '{}'
  call 48 set_preferences '{"drawing_tools_folded":false}'
  call 49 set_option_columns '{"columns":["bid","ask","iv","delta"]}'
  call 50 build_strategy '{"symbol":"SPY","preset":"Bull Call Spread"}'; sleep 4; call 51 save_strategy '{"name":"Agent spread"}'
  call 52 list_strategies '{}'
  call 53 new_window '{}'; sleep 3; call 54 list_windows '{}'; call 55 list_tabs '{}'; call 56 close_window '{"window":2}'; sleep 1
  call 57 list_windows '{}'; call 58 close_window '{"window":1}'
  call 59 undo '{}'; sleep 3; call 60 list_windows '{}'; call 61 set_grid '{"rows":2,"cols":2,"window":1}'; sleep 2; call 62 list_windows '{}'
  call 63 undo '{}'; sleep 2; call 64 list_windows '{}'
  call 65 new_tab '{"window":1,"symbol":"MSFT"}'; sleep 3; call 66 list_tabs '{}'; call 67 screenshot '{}'
  call 68 select_tab '{"window":1}'; call 69 list_tabs '{}'; call 70 close_tab '{"window":3}'; sleep 1; call 71 list_tabs '{}'; } | ../../core/target/release/chartizer-mcp > mcp.out
python3 - <<'PY'
import json
r = {m["id"]: m for m in map(json.loads, open("mcp.out"))}
assert r[1]["result"]["serverInfo"]["name"] == "chartizer", r[1]
tools = r[2]["result"]["tools"]
print(len(tools), "tools")
assert len(tools) >= 60, tools
def ok(i):
    res = r[i]["result"]
    assert not res.get("isError"), (i, res)
    return res["content"][0]
def text(i):
    return json.loads(ok(i)["text"])
assert text(3) == "ok"
assert text(4)["short"] == "RSI"
st = text(5)
assert st["symbol"] == "AAPL" and [s["short"] for s in st["indicators"]] == ["RSI"], st
assert any("INTC" in sec["symbols"] for sec in text(6)["sections"]), text(6)
assert len(text(7)["c"]) == 5
ok(8); ok(9)
st = text(10)
assert st["symbol"] == "AAPL" and st["indicators"] == [], st
assert ok(11)["type"] == "image"
tf = text(12)
assert [g["title"] for g in tf["groups"]] == ["Minutes", "Hours", "Days", "Weeks", "Months"], tf
assert sum(len(g["intervals"]) for g in tf["groups"]) == 24 and tf["current"] and tf["favorites"], tf
ps = text(13)
assert ps["auto"] is False and abs(ps["stretch"] - 1.5) < 1e-6, ps
assert abs(text(14)["stretch"] - 1.5) < 1e-6
d = text(15)
assert d["futures_root"].startswith("ZC") and d["contract_month"], d
assert len(text(16)["charts"]) == 2
# Window and grid commands (the shell's; one window, no tabs).
g = text(17)
assert g["charts"][1]["timeframe"] == "1h" and g["charts"][1]["own_timeframe"] and not g["charts"][0]["own_timeframe"], g
g = text(18)
assert g["shared_timeframe"] == "W" and g["charts"][0]["timeframe"] == "W" and g["charts"][1]["timeframe"] == "1h", g
g = text(19)
assert [c["timeframe"] for c in g["charts"]] == ["W", "W"] and not any(c["own_timeframe"] for c in g["charts"]), g
assert text(20)["charts"][1]["symbol"] == "MSFT"
assert text(21)["watchlist_shown"] is False
assert text(22)[0]["showing"] == 1
assert text(23)["window"] == 2, text(23)
for i in (24, 25, 26, 27, 30):
    ok(i)
w = text(29)
assert len(w) == 2 and w[0]["layout"] and w[0]["watchlist_shown"] is False, w
ok(31)
# Extended-hours shading (the Chart style popover's settings, item 17).
p = text(32)
assert p["extended_hours_color"] == "#2962FF" and p["extended_hours_opacity"] == 25, p
# A collapsed section (item 3): written to prefs.json, the rows under it hidden (screenshot kept).
ok(33); ok(34)
import base64, os, glob
os.makedirs("shots", exist_ok=True)
open("shots/mcp-collapsed-stocks.png", "wb").write(base64.b64decode(ok(35)["data"]))
prefs = json.load(open(os.environ["XDG_CONFIG_HOME"] + "/chartizer/prefs.json"))
assert any(k.endswith("|STOCKS") for k in prefs["watchlist.collapsed"]), prefs
# Settings export / import (item 18): the file holds the watchlists; importing it again changes nothing.
ok(36)
b = json.load(open(os.environ["TMPD"] + "/cz-export.json"))
assert b["chartizer"] == 1 and "watchlists.json" in b["files"] and "prefs.json" in b["files"], b.keys()
assert text(37)["changed"] == [], text(37)
# Chart style (item 6): the change is the chart's, saved with it.
cs = text(38)
assert abs(cs["thickness"] - 0.3) < 1e-9 and cs["upBody"] == "#26A69A", cs
saved = json.load(open(os.environ["XDG_CONFIG_HOME"] + "/chartizer/chart.json"))
assert abs(saved["chartStyle"]["thickness"] - 0.3) < 1e-9, saved.get("chartStyle")
# Index sources and perpetual stats (items 1, 2).
ix = text(39)
assert ix["index"] == "Nasdaq 100" and [f["feed"] for f in ix["feeds"]] == ["perp", "futures", "cash"], ix
assert text(40) == {"symbol": "NAS100", "feed": "cash", "shows": "NDX"}, text(40)
ps = text(41)
assert ps["funding_period"] == "1h" and ps["line"].startswith("funding "), ps
assert text(42)["feed"] == "automatic"
# Zoom remembered as a candle width across timeframes (item 7), saved for the next start.
assert abs(text(43)["candle_width"] - 12) < 0.6, text(43)
ok(44)
assert abs(text(45)["candle_width"] - 12) < 1.2, text(45)
z = json.load(open(os.environ["XDG_CONFIG_HOME"] + "/chartizer/zoom.json"))
assert abs(z["*|w"] - 12) < 1.2, z
# The drawing-tools strip folds and unfolds through AI control, remembered in prefs.json (item 10).
ok(46); ok(48)
open("shots/mcp-tools-folded.png", "wb").write(base64.b64decode(ok(47)["data"]))
p = json.load(open(os.environ["XDG_CONFIG_HOME"] + "/chartizer/prefs.json"))
assert "draw.railCollapsed" not in p, p
# The chain's columns (item 12): the key the Options window's Columns menu reads.
ok(49)
p = json.load(open(os.environ["XDG_CONFIG_HOME"] + "/chartizer/prefs.json"))
assert p["options.columns"] == ["bid", "ask", "iv", "delta"], p
# Saved strategies (item 13): the agent's strategy saved in strategies.json, listed back.
ok(50); ok(51)
assert any(x["name"] == "Agent spread" for x in text(52)), text(52)
sv = json.load(open(os.environ["XDG_CONFIG_HOME"] + "/chartizer/strategies.json"))
assert any(x["name"] == "Agent spread" for x in sv), sv
# Several windows (item 22 / 23): a second window opens, is listed and closes; the first stays.
assert text(53)["window"] == 2, text(53)
assert [w["window"] for w in text(54)] == [1, 2], text(54)
assert len(text(55)) == 2, text(55)
ok(56)
assert [w["window"] for w in text(57)] == [1], text(57)
assert r[58]["result"].get("isError") and "last window stays open" in r[58]["result"]["content"][0]["text"], r[58]
# Undoing them (item 23): the closed window comes back, a grid change goes back.
ok(59)
assert [w["window"] for w in text(60)] == [1, 2], text(60)
ok(61)
assert text(62)[0]["layout"] != text(60)[0]["layout"], (text(60), text(62))
ok(63)
assert text(64)[0]["layout"] == text(60)[0]["layout"], (text(60), text(64))
# Window tabs (item 22): a tab next to window 1, listed in its group, shown, saved in grid.json; closed.
assert text(65)["window"] == 3, text(65)
g = [x for x in text(66) if any(t["window"] == 1 for t in x["tabs"])][0]
assert [t["window"] for t in g["tabs"]] == [1, 3] and g["showing"] == 3, text(66)
assert any(t["title"].startswith("MSFT") for t in g["tabs"]), g
open("shots/mcp-tabs.png", "wb").write(base64.b64decode(ok(67)["data"]))
g = [x for x in text(69) if any(t["window"] == 1 for t in x["tabs"])][0]
assert g["showing"] == 1, text(69)
ok(70)
g = [x for x in text(71) if any(t["window"] == 1 for t in x["tabs"])][0]
assert [t["window"] for t in g["tabs"]] == [1], text(71)
gj = json.load(open(os.environ["XDG_CONFIG_HOME"] + "/chartizer/grid.json"))
assert "tabs" not in gj, gj
print("MCP OK")
PY
# show_event_card, both answers on a known chart (demo AAPL daily: earnings and dividend bubbles in view). A date
# no bubble is near is a plain error listing the bubbles in view; the first one listed then opens.
init='{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}'
{ echo "$init"; call 2 select_tab '{"window":1}'; call 3 set_grid '{"rows":1,"cols":1}'; call 4 set_symbol '{"symbol":"AAPL"}'
  call 5 set_timeframe '{"timeframe":"D"}'; sleep 3; call 6 show_event_card '{"type":"dividend","date":"1990-01-02"}'; } \
  | ../../core/target/release/chartizer-mcp > ev1.out
spot=$(python3 - <<'PY'
import json, re
r = {m["id"]: m for m in map(json.loads, open("ev1.out"))}
res = r[6]["result"]
assert res.get("isError"), ("a bubble far from any event opened", res)
m = re.search(r"in view: (earnings|dividend) (\d{4}-\d\d-\d\d)", res["content"][0]["text"])
assert m, ("the miss should list the bubbles in view", res)
print(json.dumps({"type": m.group(1), "date": m.group(2)}))
PY
)
{ echo "$init"; call 2 show_event_card "$spot"; call 3 show_event_card '{"hide":true}'; } | ../../core/target/release/chartizer-mcp > ev2.out
python3 - <<'PY'
import json
r = {m["id"]: m for m in map(json.loads, open("ev2.out"))}
assert not r[2]["result"].get("isError"), ("a bubble in view didn't open", r[2])
assert not r[3]["result"].get("isError"), r[3]
print("show_event_card:", r[2]["result"]["content"][0]["text"])
PY
pkill -f target/release/chartizer || true
)

screenshots() (
set -e
mkdir -p shots
run() { name=$1; shift; env "$@" CHARTIZER_SCREENSHOT=$PWD/shots/$name.png timeout 90 xvfb-run -a -s "-screen 0 1600x1000x24" dbus-run-session ./target/release/chartizer || true; [ -s shots/$name.png ] || echo "::warning::$name.png was not written"; }
run spy-weekly CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=W CHARTIZER_HOVER=700,300
run btc-daily-studies CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_INTERVAL=D CHARTIZER_STUDIES=BB,RSI,MACD
run aapl-hourly-dark CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=1h CHARTIZER_DARK=1 CHARTIZER_STUDIES=VWAP,RSI
run demo-offline CHARTIZER_DEMO=1 CHARTIZER_STUDIES=BB,RSI
run drawings CHARTIZER_DEMO=1 CHARTIZER_DRAW_DEMO=1 CHARTIZER_HOVER=900,300
run compare CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=D CHARTIZER_COMPARE=QQQ,IWM,NVDA/AMD
run formula CHARTIZER_SYMBOL="(NVDA+AMD)/2" CHARTIZER_INTERVAL=D
run grid-2x2 CHARTIZER_GRID=2x2 CHARTIZER_INTERVAL=D CHARTIZER_HOVER=300,200
run grid-1-2-dark CHARTIZER_GRID="1 / 2" CHARTIZER_DARK=1 CHARTIZER_INTERVAL=D
# Dragged dividers (rows 65/35, each row's cells their own widths) and the shared crosshair across the charts.
run grid-dragged CHARTIZER_GRID=2x2 CHARTIZER_GRID_SIZES="0.65,0.35;0.3,0.7;0.6,0.4" CHARTIZER_INTERVAL=D CHARTIZER_HOVER=250,200
rm -f $XDG_CONFIG_HOME/chartizer/grid.json
# Crypto from Kraken, Binance and OKX (public market data).
run kraken-btc CHARTIZER_SYMBOL=KRAKEN:BTCUSD CHARTIZER_INTERVAL=4h
run binance-btc CHARTIZER_SYMBOL=BINANCE:BTCUSDT CHARTIZER_INTERVAL=1h
run okx-btc CHARTIZER_SYMBOL=OKX:BTCUSDT CHARTIZER_INTERVAL=D
run drawings-dark CHARTIZER_DEMO=1 CHARTIZER_DRAW_DEMO=1 CHARTIZER_DARK=1
run events-aapl CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D
run theme-midnight-tokyo CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=1h CHARTIZER_PREFS='{"appearance":"dark","darkTheme":"midnight","chart.timeZone":"Asia/Tokyo"}'
# Extended-hours shading in a color of one's own (Chart style popover).
run eth-shading CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=15m CHARTIZER_PREFS='{"chart.extHoursColor":"#2962FF","chart.extHoursOpacity":30}'
run theme-solar CHARTIZER_DEMO=1 CHARTIZER_PREFS='{"appearance":"light","lightTheme":"solar"}'
run theme-custom-dark CHARTIZER_DEMO=1 CHARTIZER_THEME_DEMO=1 CHARTIZER_STUDIES=BB,RSI CHARTIZER_PREFS='{"appearance":"dark"}'
# Watchlist rows: a tick flash kept lit, futures names under the tickers.
run tick-flash CHARTIZER_DEMO=1 CHARTIZER_FLASH=AAPL
# A watchlist of its own (in a config folder of its own: it is saved).
listed() { name=$1; list=; for s in $2; do list="$list,{\"op\":\"add\",\"symbol\":\"$s\"}"; done; shift 2
  run $name XDG_CONFIG_HOME=$TMPD/$name-config CHARTIZER_DEMO=1 CHARTIZER_WATCHLIST_OPS="[{\"op\":\"newList\",\"name\":\"Test\",\"id\":\"B0000000-0000-4000-8000-000000000002\"}$list]" "$@"; }
# Logos, the post-market line under the price, D (delayed) / EOD badges.
listed watchlist-badges 'AAPL SPY CL1! GC1! ZCZ26 FRED:SOFR US10Y DE10Y COINBASE:BTCUSD NVDA/AMD' CHARTIZER_DEMO_EXT=AAPL,SPY
# A Hyperliquid perpetual: funding and open interest under the legend; an index name's source on its Feed button.
run hl-perp CHARTIZER_SYMBOL=HYPERLIQUID:BTCUSD.P CHARTIZER_INTERVAL=1h CHARTIZER_SCREENSHOT_DELAY=6000
run index-nas100 CHARTIZER_SYMBOL=NAS100 CHARTIZER_INTERVAL=1h CHARTIZER_SCREENSHOT_DELAY=5000
listed futures-names 'ZC1! ZCZ26 CL2! ES1! GC1! SPY'
# The scale capsule (inverted, axis stretched), volume profiles and net dollar volume (venue sums load after
# the bars: a longer wait).
# An indicator pane squeezed on its own axis (RSI's 30 / 70 lines closer together), the price chart untouched.
run tools-folded CHARTIZER_DEMO=1 CHARTIZER_PREFS='{"draw.railCollapsed":true}'
run pane-stretch CHARTIZER_DEMO=1 CHARTIZER_STUDIES=RSI,MACD CHARTIZER_SCALE=pane
run scale-inverted CHARTIZER_DEMO=1 CHARTIZER_SCALE=invert,stretch
run volume-profile CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=D CHARTIZER_STUDIES=VPVR,VP CHARTIZER_SCREENSHOT_DELAY=6000
run net-volume CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_INTERVAL=D CHARTIZER_STUDIES='Net $ Vol' CHARTIZER_SCREENSHOT_DELAY=12000
# The volume and the moving averages are indicators: removed, the price takes the volume's band.
# (Their own config folder: what they save stays out of the other shots.)
run volume-removed XDG_CONFIG_HOME=$TMPD/volume-config CHARTIZER_DEMO=1 CHARTIZER_STUDIES=-Vol,RSI
run volume-and-averages-removed XDG_CONFIG_HOME=$TMPD/volume-config CHARTIZER_DEMO=1 CHARTIZER_STUDIES=-Vol,-MA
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
# I6: a saved default for RSI (Length 21, pink; prefs.json "indicator.defaults" in the Mac's encoding): a new RSI
# starts from it, and its settings show Save as my default and Reset (to my default / to the shipped default).
I6='{"indicator.defaults":{"RSI":"{\"colorHex\":\"#E91E63\",\"id\":\"D0000000-0000-4000-8000-000000000001\",\"kind\":\"RSI\",\"params\":[21]}"}}'
screen i6-save-default CHARTIZER_DEMO=1 CHARTIZER_PREFS="$I6" CHARTIZER_STUDIES=RSI CHARTIZER_POPUP=studies
run i6-default-on-chart CHARTIZER_DEMO=1 CHARTIZER_PREFS="$I6" CHARTIZER_STUDIES=RSI
# The moving averages and the volume in the indicator list (Shown, Remove), the volume hidden.
screen settings-builtins CHARTIZER_DEMO=1 CHARTIZER_PREFS='{"chart.hidden":["volume"]}' CHARTIZER_POPUP=studies
# VWAP anchored to the week with ±1σ and ±2σ bands: its settings rows, and the chart.
VW='{"studies":[{"id":"V","kind":"VWAP","params":[1,2,3],"colorHex":"#2962FF","vw":{"anchor":"W","bands":[true,true,false],"fill":true}}]}'
screen settings-vwap CHARTIZER_DEMO=1 CHARTIZER_INTERVAL=15m CHARTIZER_SETTINGS="$VW" CHARTIZER_POPUP=studies
# VWAP from a date: the From field and its Quick dates menu.
VWD='{"studies":[{"id":"V","kind":"VWAP","params":[1,2,3],"colorHex":"#2962FF","vw":{"anchor":"t:1767225600","bands":[true,false,false],"fill":true}}]}'
screen settings-vwap-date CHARTIZER_DEMO=1 CHARTIZER_INTERVAL=15m CHARTIZER_SETTINGS="$VWD" CHARTIZER_POPUP=studies CHARTIZER_DATE_PRESETS=1
run vwap-week-bands CHARTIZER_DEMO=1 CHARTIZER_INTERVAL=15m CHARTIZER_SETTINGS="$VW"
# The chart's right-click menu over the volume (selected, drawn stronger): Visual Order, Arrange All, Remove Volume.
screen chart-menu-volume CHARTIZER_DEMO=1 CHARTIZER_STUDIES=BB CHARTIZER_CHART_MENU=volume
# A click in an indicator pane selects its indicator; the menu there removes it ("Remove RSI").
screen chart-menu-pane CHARTIZER_DEMO=1 CHARTIZER_STUDIES=RSI CHARTIZER_CHART_MENU=pane
# Undo of the person's own change: RSI then MACD added, one Ctrl+Z (RSI stays, MACD is gone).
screen undo-own-change XDG_CONFIG_HOME=$TMPD/undo-config CHARTIZER_DEMO=1 CHARTIZER_UNDO_DEMO=1
screen search-toyota CHARTIZER_DEMO=1 CHARTIZER_SEARCH=toyota
screen search-crude CHARTIZER_DEMO=1 CHARTIZER_SEARCH=crude
screen search-btc-venues CHARTIZER_DEMO=1 CHARTIZER_SEARCH=btc
LAY='{"layouts":[{"id":"C0000000-0000-4000-8000-000000000001","name":"Swing","interval":"D","chartStyle":{"type":"Candles"},"studies":[],"movingAverages":[],"hidden":[],"logScale":false,"percentScale":false,"inverted":false,"autoScale":true,"extendedHours":true}],"current":"C0000000-0000-4000-8000-000000000001","includeSymbol":false}'
mkdir -p $XDG_CONFIG_HOME/chartizer && echo "$LAY" > $XDG_CONFIG_HOME/chartizer/layouts.json
screen layouts-menu CHARTIZER_DEMO=1 CHARTIZER_POPUP=layouts
rm $XDG_CONFIG_HOME/chartizer/layouts.json
screen grid-menu CHARTIZER_DEMO=1 CHARTIZER_POPUP=grid
# Custom starred timeframes as chips, and the full picker open.
screen timeframes-custom CHARTIZER_DEMO=1 CHARTIZER_PREFS='{"tf.favorites":["1m","2h","D","W"]}' CHARTIZER_POPUP=timeframes
rm -f $XDG_CONFIG_HOME/chartizer/grid.json
screen events-card CHARTIZER_DEMO=1 CHARTIZER_EVENTS=card
screen extended-line CHARTIZER_DEMO=1 CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D CHARTIZER_EXT_LINE=1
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
# The payoff zoomed in to 40 % of its price range around the middle (compare options-condor-dark).
screen options-payoff-zoom CHARTIZER_DEMO=1 CHARTIZER_POPUP=options CHARTIZER_OPTIONS_PRESET="Iron Condor" CHARTIZER_PAYOFF_ZOOM=0.4
# The Financials title's symbol switcher open (the current watchlist before typing).
screen financials-switch CHARTIZER_DEMO=1 CHARTIZER_POPUP=financials CHARTIZER_PANEL_SWITCH=1
screen options-condor-dark CHARTIZER_DEMO=1 CHARTIZER_POPUP=options CHARTIZER_OPTIONS_PRESET="Iron Condor" CHARTIZER_DARK=1
screen portfolios CHARTIZER_DEMO=1 CHARTIZER_POPUP=portfolios
run style-area CHARTIZER_DEMO=1 CHARTIZER_SETTINGS='{"chartStyle":{"type":"Area","areaOpacity":0.5,"lineColor":"#E91E63","lineWidth":3}}'
# Wider screen: the header (and the Feed button at its end) is wider than 1440 points.
SCREEN_SIZE=1920x1080 screen index-feed-menu CHARTIZER_DEMO=1 CHARTIZER_SYMBOL=NAS100 CHARTIZER_POPUP=feed
screen style-popover CHARTIZER_DEMO=1 CHARTIZER_PREFS='{"chart.extHoursColor":"#2962FF","chart.extHoursOpacity":30}' CHARTIZER_POPUP=style
screen compare-popover CHARTIZER_DEMO=1 CHARTIZER_COMPARE=QQQ,AAPL/MSFT CHARTIZER_POPUP=compare
# Settings sync through a folder: on for this run (not saved), synced once with a temp folder.
screen sync-settings CHARTIZER_DEMO=1 CHARTIZER_SYNC=1 CHARTIZER_SYNC_DIR=$TMPD/czsync CHARTIZER_POPUP=sync
# Settings > Data sources: the brokers, nothing connected (demo mode never reads the keyring).
screen data-sources CHARTIZER_DEMO=1 CHARTIZER_POPUP=data-sources
# Settings > Sync > Import…: a file from another device brings its list in (merged, nothing dropped).
echo '{"chartizer":1,"files":{"watchlists.json":{"version":1,"watchlists":[{"id":"D0000000-0000-4000-8000-000000000001","name":"Imported","symbols":["###FROM FILE","AMD","AVGO"]}]}}}' > $TMPD/import.json
screen settings-imported CHARTIZER_DEMO=1 CHARTIZER_IMPORT=$TMPD/import.json
# README features: two more chart types, log and percent scale, the 12-month timeframe, the time axis in
# another zone with the runner's own as a second row (intraday), another index name's sources, a crypto
# coin's exchanges and the search across FX, bonds and economic data.
run type-heikin-ashi CHARTIZER_DEMO=1 CHARTIZER_SETTINGS='{"chartStyle":{"type":"Heikin-Ashi"}}'
run type-baseline CHARTIZER_DEMO=1 CHARTIZER_SETTINGS='{"chartStyle":{"type":"Baseline"}}'
run scale-log CHARTIZER_DEMO=1 CHARTIZER_SCALE=log
run scale-percent CHARTIZER_DEMO=1 CHARTIZER_SCALE=percent
run tf-12m CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=12M
run tz-tokyo-15m CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=15m CHARTIZER_PREFS='{"chart.timeZone":"Asia/Tokyo","chart.showLocalTime":true}'
SCREEN_SIZE=1920x1080 screen index-feed-us500 CHARTIZER_DEMO=1 CHARTIZER_SYMBOL=US500 CHARTIZER_POPUP=feed
SCREEN_SIZE=1920x1080 screen crypto-feed-menu CHARTIZER_DEMO=1 CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_POPUP=feed
screen search-eurusd CHARTIZER_DEMO=1 CHARTIZER_SEARCH=eurusd
screen search-us10y CHARTIZER_DEMO=1 CHARTIZER_SEARCH=us10y
screen search-unrate CHARTIZER_DEMO=1 CHARTIZER_SEARCH=unrate
# README claims not seen yet (2026-12-16 validation): named <claim>-<what>; the claim -> capture table is in
# the header of the "README claims" step below.
# C12: a click on a moving average's line selects it (the menu opened there: Visual Order, Remove).
screen c12-select-line CHARTIZER_DEMO=1 CHARTIZER_SETTINGS="$SET" CHARTIZER_CHART_MENU=line
# S5: a broker's sign-in ended (a dummy E*TRADE credential, never stored): the Reconnect bar; the freshest
# quote: a made-up E*TRADE quote newer than Yahoo's wins, the label says so ("E*TRADE · after hours · Yahoo history").
screen s5-signin-ended-prompt CHARTIZER_DEMO=1 CHARTIZER_FAKE_ENDED=etrade
screen s5-signin-ended-settings CHARTIZER_DEMO=1 CHARTIZER_FAKE_ENDED=etrade CHARTIZER_POPUP=data-sources
run s5-freshest-broker CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D CHARTIZER_FAKE_FRESH=etrade CHARTIZER_SCREENSHOT_DELAY=12000
run s5-freshest-yahoo CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D CHARTIZER_FAKE_FRESH=etrade:stale CHARTIZER_SCREENSHOT_DELAY=12000
# S6: the cache. Live charts and AAPL's financials fill it (own cache folder); then with no network
# (CHARTIZER_OFFLINE) the financials show the copy kept; the cache line (size, 200 MB limit) after them.
export XDG_CACHE_HOME=$TMPD/s6-cache
run s6-cache-fill-chart CHARTIZER_SYMBOL=MSFT CHARTIZER_INTERVAL=D
screen s6-cache-online-financials CHARTIZER_SYMBOL=AAPL CHARTIZER_POPUP=financials CHARTIZER_FIN_TAB=overview
screen s6-cache-offline-financials CHARTIZER_OFFLINE=1 CHARTIZER_SYMBOL=AAPL CHARTIZER_POPUP=financials CHARTIZER_FIN_TAB=overview
SCREEN_SIZE=1440x1200 screen s6-cache-size CHARTIZER_SYMBOL=AAPL CHARTIZER_POPUP=data-sources
du -sh "$XDG_CACHE_HOME" || true; find "$XDG_CACHE_HOME" -type f | head -40 > shots/s6-cache-files.txt || true
unset XDG_CACHE_HOME
# T4: a damaged watchlists.json is moved aside (kept, never written over) and the person told.
mkdir -p $TMPD/t4-config/chartizer && echo '{"version":1,"watchlists":[{"id":' > $TMPD/t4-config/chartizer/watchlists.json
screen t4-damaged-kept-aside XDG_CONFIG_HOME=$TMPD/t4-config CHARTIZER_DEMO=1
SCREEN_SIZE=1440x1200 screen t4-damaged-settings-line XDG_CONFIG_HOME=$TMPD/t4-config CHARTIZER_DEMO=1 CHARTIZER_POPUP=data-sources
ls -la $TMPD/t4-config/chartizer | tee shots/t4-damaged-files.txt
# Bugs under repair, so the next run shows them fixed: the grid legend (grid-2x2), the 12M dividend bubbles
# (tf-12m), the formula's source label (formula), the label on the price pane (btc-daily-studies), the own
# zone's second time row (tz-tokyo-15m), real AAPL earnings bubbles (events-aapl), FRED search (search-unrate).
screen search-unemployment CHARTIZER_SEARCH="unemployment rate"
ls -la shots
test -s shots/demo-offline.png
)

readme_claims() (
mkdir -p shots/claims
# A1: a fresh start has AI control off (no control socket without the setting or CHARTIZER_MCP).
export CHARTIZER_SOCKET=$TMPD/czc/control.sock XDG_CONFIG_HOME=$TMPD/czclaims
ready=$TMPD/ready-a1; rm -f "$ready"
CHARTIZER_DEMO=1 CHARTIZER_READY="$ready" xvfb-run -a -s "-screen 0 1600x1000x24" dbus-run-session ./target/release/chartizer & a1=$!
for i in $(seq 600); do [ -e "$ready" ] && break; sleep 0.1; done; sleep 2
if [ -S "$CHARTIZER_SOCKET" ]; then echo "A1 off-by-default FAIL: a control socket on a fresh start" | tee shots/claims/a1-off-by-default.txt
else echo "A1 off-by-default PASS: no control socket on a fresh start (ready: $([ -e "$ready" ] && echo yes || echo no))" | tee shots/claims/a1-off-by-default.txt; fi
pkill -f target/release/chartizer || true; wait $a1 || true
# Everything else on live data, AI control on, a made-up E*TRADE quote fresher than Yahoo's (S5).
CHARTIZER_MCP=1 CHARTIZER_FAKE_FRESH=etrade xvfb-run -a -s "-screen 0 1600x1000x24" dbus-run-session ./target/release/chartizer &
for i in $(seq 60); do test -S "$CHARTIZER_SOCKET" && break; sleep 1; done
sleep 5
timeout 1200 python3 ../../scripts/readme-claims.py --mcp ../../core/target/release/chartizer-mcp --out shots/claims --platform linux || echo "::warning::readme-claims ended early"
pkill -f target/release/chartizer || true
# S7: quiet when idle. A live 1m BTC chart with the core's request log (CHARTIZER_NET_LOG), on a display
# with a window manager (openbox: minimising needs one): requests in 60 s shown, then in 60 s minimised
# (xdotool); the second should be 0 or near it.
unset CHARTIZER_SOCKET; export XDG_CONFIG_HOME=$TMPD/czidle
Xvfb :79 -screen 0 1440x900x24 & xv=$!; sleep 1; DISPLAY=:79 openbox & ob=$!; sleep 1
log=$TMPD/s7-net.log; rm -f "$log"
DISPLAY=:79 CHARTIZER_NET_LOG="$log" CHARTIZER_SYMBOL=COINBASE:BTCUSD CHARTIZER_INTERVAL=1m dbus-run-session ./target/release/chartizer & s7=$!
n() { [ -f "$log" ] && wc -l < "$log" | tr -d ' ' || echo 0; }
sleep 60; a=$(n)
DISPLAY=:79 xdotool search --sync --onlyvisible --class chartizer windowminimize %@ || echo "xdotool minimise failed"
sleep 5; b=$(n); sleep 60; c=$(n)
{ echo "requests in the first 60 s shown: $a"; echo "in the 60 s after 5 s minimised: $((c - b))"; tail -20 "$log" 2>/dev/null; } | tee shots/claims/s7-idle-requests.txt
kill $s7 $ob $xv 2>/dev/null || true; wait $s7 2>/dev/null || true
)

# (Not `checks || …`: bash ignores a function's own `set -e` there, and a failed check would pass.)
[[ $what == mcp || $what == all ]] && { mcp_checks; [[ $? == 0 ]] || { echo "::error::AI control checks failed"; status=1; }; }
[[ $what == shots || $what == all ]] && { screenshots; [[ $? == 0 ]] || { echo "::error::screenshots failed"; status=1; }; }
[[ $what == claims || $what == all ]] && { readme_claims; [[ $? == 0 ]] || { echo "::error::README claims failed"; status=1; }; }
[[ $status == 0 ]] && echo "Linux checks passed: apps/linux/shots/" || echo "Linux checks FAILED (apps/linux/shots/ has what ran)"
exit $status
