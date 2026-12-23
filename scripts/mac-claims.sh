#!/bin/bash
# The Mac app's README claims (was a step of .github/workflows/apple.yml): test copies of dist/Chartizer.app
# (scripts/test-copy.sh: their own data folder, AI control on), live data, driven by scripts/readme-claims.py; MCP
# screenshots, plus scripts/mac-window-shots.sh for panel windows the MCP screenshot doesn't take. Run after
# ./build.sh mac, from anywhere:
#   scripts/mac-claims.sh [out folder, default mac-claims]
# Evidence in the out folder. README "Features" claim -> capture:
#   C1..C5, C7, C10..C13 (visual order, themes), I1, I2, I4..I6, D1, S1..S3, S8, F3, P1, P2, T1..T3, W3:
#     claims.txt / claims.json (a PASS / FAIL line per check, what the app answered) and <claim>-<what>.png
#     (as on Linux and Windows: c1-type-*.png, c11-event-card.png, c12-visual-order-volume-front.png,
#     c13-custom-theme-export-import.png, s5-freshest-broker-label.png …)
#   C13 theme editor         c13-theme-editor.png (MCP) and theme-editor-window-*.png (the editor's window)
#   S5 freshest quote        claims: S5 freshest-broker-label (CHARTIZER_FAKE_FRESH=etrade: "E*TRADE · after hours · Yahoo history")
#   S5 sign-in ended prompt  claims-signin-ended.txt (etrade needs_reconnect), s5-signin-ended.png
#   S6 cache, last copy      claims-fill-cache.txt, s6-cache-online-financials.png; offline (CHARTIZER_OFFLINE=1,
#                            same CHARTIZER_CACHE_DIR): s6-offline-window-*.png (the Financials window)
#   A1 off by default        a1-off-by-default.txt (a copy with fresh prefs has no control socket)
#   W3 FRED search           claims: W3 search-unrate / search-fred-unrate / search-unemployment-rate
#   C12 click-to-select      c12-select-line.png (CHARTIZER_SELECT=line), claims-select.txt

cd "$(dirname "$0")/.." || exit 1
[ -d dist/Chartizer.app ] || { echo "error: build first: ./build.sh mac" >&2; exit 1; }
OUT=${1:-mac-claims}
CACHE=$(mktemp -d /tmp/mac-claims-cache.XXXXXX); trap 'rm -rf "$CACHE"' EXIT
mkdir -p "$OUT" "$CACHE"
copy() { # name, KEY=VALUE…: a test copy started, its window shown; sets PID and SOCK
  local name=$1; shift
  local o; o=$(scripts/test-copy.sh start "$name" dist/Chartizer.app -- CHARTIZER_CACHE_DIR="$CACHE" "$@") || return 1
  PID=$(echo "$o" | awk '/^pid/{print $2}'); SOCK=$(echo "$o" | awk '/^socket/{print $2}')
  osascript -e "tell application id \"local.chartizer.tc-$name\" to reopen" >/dev/null 2>&1 || true
  sleep 10
}
claims() { CHARTIZER_SOCKET="$SOCK" timeout 1500 python3 scripts/readme-claims.py --mcp dist/Chartizer.app/Contents/MacOS/chartizer-mcp --out "$OUT" --platform mac "$@" || echo "::warning::readme-claims $* ended early"; }
# A1: AI control is off on a fresh start (prefs.json without aiControl: no control socket).
mkdir -p .test-copies/ci-off/data && echo '{}' > .test-copies/ci-off/data/prefs.json
copy ci-off
[ -S "$SOCK" ] && echo "A1 off-by-default FAIL: a control socket with fresh prefs" | tee "$OUT/a1-off-by-default.txt" \
  || echo "A1 off-by-default PASS: no control socket with fresh prefs" | tee "$OUT/a1-off-by-default.txt"
scripts/test-copy.sh stop ci-off
# Every claim AI control can read back, a made-up E*TRADE quote fresher than Yahoo's (S5).
copy ci-claims CHARTIZER_FAKE_FRESH=etrade
CHARTIZER_FAKE_FRESH=etrade claims
scripts/test-copy.sh stop ci-claims
# S5: a broker's sign-in ended (a dummy E*TRADE credential, never saved): needs_reconnect and the prompt.
copy ci-ended CHARTIZER_FAKE_ENDED=etrade
claims --scenario signin-ended
scripts/test-copy.sh stop ci-ended
# S6: the cache filled online, then the Financials window with no network shows the copy kept.
copy ci-fill
claims --scenario fill-cache
scripts/test-copy.sh stop ci-fill
copy ci-offline CHARTIZER_OFFLINE=1 CHARTIZER_SYMBOL=AAPL CHARTIZER_DO=run:financials
sleep 5; scripts/mac-window-shots.sh "$PID" "$OUT/s6-offline-window"
claims --scenario offline-financials
scripts/test-copy.sh stop ci-offline
# C13: a custom theme made, then the editor open on it (CHARTIZER_THEME_EDIT in the style settings window).
copy ci-theme
tid=$(claims --scenario make-theme | awk -F= '/^THEME_ID=/{print $2}')
mkdir -p .test-copies/ci-editor/data && cp .test-copies/ci-theme/data/themes.json .test-copies/ci-editor/data/ 2>/dev/null || true
scripts/test-copy.sh stop ci-theme
if [ -n "$tid" ]; then
  copy ci-editor CHARTIZER_THEME_EDIT="$tid" CHARTIZER_POPOVER=style
  sleep 3; scripts/mac-window-shots.sh "$PID" "$OUT/theme-editor-window"
  claims --scenario theme-editor
  scripts/test-copy.sh stop ci-editor
fi
# C12: click-to-select, as a click would (CHARTIZER_SELECT=line: the front-most line at a recent bar).
copy ci-select CHARTIZER_SYMBOL=SPY CHARTIZER_INTERVAL=D CHARTIZER_SELECT=line
claims --scenario select
scripts/test-copy.sh stop ci-select
scripts/test-copy.sh clean
ls -la "$OUT"
