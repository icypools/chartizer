#!/bin/bash
# What a build of the Mac app costs to run, measured in a hidden test copy (scripts/test-copy.sh; no sudo): the app's
# size, launch time to the first chart frame with bars, memory (phys_footprint, what Activity Monitor shows) after
# launch, after browsing 20 symbols and after a wait, the requests a minute and the wake-ups a second while left alone
# (shown, then minimized), the cache written while browsing, and the CPU of a live BTC-USD 1m chart. Fails when a number
# is over its budget (below). Not in CI: shared runners' memory, network and timing are too noisy (CI checks the size
# alone: scripts/size-budget.sh).
#
#   scripts/resource-check.sh <app> [idle minutes] [out dir]
#     idle minutes: how long to leave the copy alone for the requests a minute and the late memory (default 5)
#   RES_NAME names the copy (default res-check); RES_ENV="KEY=VALUE …" passes more debug hooks.
# Budgets (env, to override): RES_MAX_LAUNCH_S (6), RES_MAX_MB_LAUNCH (220), RES_MAX_MB_BROWSE (320),
# RES_MAX_REQ_MIN (40, idle: the default watchlist's 16 quotes twice a minute while their markets are open, and the chart's
# bars; next to nothing while closed), RES_MAX_WAKES (18 a second, idle: 3 without coins in the list, the rest is every
# trade of its two and their flashes), RES_MAX_WAKES_MIN (3, minimized), RES_MAX_BTC_CPU (12 %), and the size budget of
# scripts/size-budget.sh.
# Uses the debug hooks CHARTIZER_NET_LOG (every request the core sends), CHARTIZER_PAINT_LOG (first chart frame) and
# CHARTIZER_PUSH_EVERY (the hidden copy's own timer, slowed).
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
APP=${1:?app}; MINUTES=${2:-5}; OUT=${3:-${TMPDIR:-/tmp}/resource-check}
NAME=${RES_NAME:-res-check}
TC="$ROOT/scripts/test-copy.sh"
mkdir -p "$OUT"; rm -f "$OUT/net.log" "$OUT/paint.txt"
trap '"$TC" stop $NAME >/dev/null 2>&1 || true' EXIT
fail=0
over() { # name value budget
  if python3 -I -c "import sys; sys.exit(0 if float(sys.argv[1]) <= float(sys.argv[2]) else 1)" "$2" "$3"; then
    printf '  %-28s %s (budget %s)\n' "$1" "$2" "$3"
  else
    printf '  %-28s %s OVER budget %s\n' "$1" "$2" "$3"; fail=1
  fi
}
# phys_footprint (MB), CPU seconds and wake-ups of a pid, from proc_pid_rusage (rusage_info_v2).
rusage() {
  python3 -I - "$1" <<'PY'
import ctypes, sys
lib = ctypes.CDLL('/usr/lib/libproc.dylib')
class TB(ctypes.Structure): _fields_ = [('numer', ctypes.c_uint32), ('denom', ctypes.c_uint32)]
tb = TB(); ctypes.CDLL('/usr/lib/libSystem.dylib').mach_timebase_info(ctypes.byref(tb))
buf = (ctypes.c_uint64 * 40)()
if lib.proc_pid_rusage(int(sys.argv[1]), 2, buf) != 0: sys.exit("resource-check: the copy quit")
print(f"{buf[9] / 1048576:.1f} {(buf[2] + buf[3]) * tb.numer / tb.denom / 1e9:.3f} {buf[4] + buf[5]}")
PY
}
# Start time of a pid (seconds since 1970, µs), from proc_pidinfo(PROC_PIDTBSDINFO).
started() {
  python3 -I - "$1" <<'PY'
import ctypes, sys
lib = ctypes.CDLL('/usr/lib/libproc.dylib')
buf = (ctypes.c_uint8 * 136)()   # struct proc_bsdinfo; pbi_start_tvsec / _tvusec at 120 / 128
n = lib.proc_pidinfo(int(sys.argv[1]), 3, ctypes.c_uint64(0), buf, 136)
if n < 136: sys.exit("resource-check: no start time")
v = ctypes.cast(buf, ctypes.POINTER(ctypes.c_uint64))
print(f"{v[15] + v[16] / 1e6:.3f}")
PY
}
mcp() { # tool json
  local s="$ROOT/.test-copies/$NAME/data/control.sock"
  (( ${#s} >= 100 )) && s="/tmp/chartizer-local.chartizer.tc-$NAME.sock"
  printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"resource-check","version":"1"}}}' \
    "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$2}}" \
    | CHARTIZER_SOCKET="$s" "$ROOT/.test-copies/$NAME/Chartizer.app/Contents/MacOS/chartizer-mcp" >/dev/null 2>&1
}
reqs() { [ -f "$OUT/net.log" ] && wc -l <"$OUT/net.log" | tr -d ' ' || echo 0; }
cache_kb() { du -sk "$ROOT/.test-copies/$NAME/data/Caches" 2>/dev/null | cut -f1 || echo 0; }

echo "resource-check: $APP"
"$ROOT/scripts/size-budget.sh" "$APP" || fail=1

start() { # more debug hooks; sets PID
  # shellcheck disable=SC2086
  "$TC" start $NAME "$APP" -- CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=1d CHARTIZER_PUSH_EVERY=5 "$@" ${RES_ENV:-} >/dev/null || exit 2
  PID=$(cat "$ROOT/.test-copies/$NAME/pid")
  T0=$(started "$PID")
  osascript -e "tell application id \"local.chartizer.tc-$NAME\" to reopen" >/dev/null
}
per() { python3 -I -c "import sys; print(f'{(float(sys.argv[2]) - float(sys.argv[1])) / float(sys.argv[3]):.1f}')" "$@"; } # from to over

# Launch: AAPL daily with the default watchlist.
start CHARTIZER_NET_LOG="$OUT/net.log" CHARTIZER_PAINT_LOG="$OUT/paint.txt" CHARTIZER_WINDOW_STATE=shown
for _ in $(seq 1 300); do [ -s "$OUT/paint.txt" ] && break; sleep 0.1; done
launch=$(python3 -I -c "import sys; print(f'{float(sys.argv[1]) - float(sys.argv[2]):.2f}')" "$(cat "$OUT/paint.txt" 2>/dev/null || echo 999)" "$T0")
sleep 20
read -r mb_launch _ <<<"$(rusage "$PID")"
cache0=$(cache_kb)

# Browsing: 20 symbols, 3 s each.
for s in MSFT NVDA AMZN GOOGL META TSLA SPY QQQ IWM ^GSPC ^VIX GC=F CL=F EURUSD=X BTC-USD ETH-USD JPM V XOM AAPL; do
  mcp set_symbol "{\"symbol\":\"$s\"}"; sleep 3
done
sleep 10
read -r mb_browse _ <<<"$(rusage "$PID")"
cache1=$(cache_kb)

# Left alone: requests a minute, wake-ups a second (after a minute's settling) and the memory at the end.
sleep 60
r0=$(reqs); read -r _ _ w0 <<<"$(rusage "$PID")"; sleep $((MINUTES * 60)); r1=$(reqs)
read -r mb_idle _ w1 <<<"$(rusage "$PID")"
req_min=$(per "$r0" "$r1" "$MINUTES"); wakes=$(per "$w0" "$w1" $((MINUTES * 60)))
cut -d' ' -f3 "$OUT/net.log" | sed 's|/v8/finance/chart/.*|/v8/finance/chart/…|' | sort | uniq -c | sort -rn | head -8 >"$OUT/hosts.txt"

# Live BTC-USD 1m: CPU over a minute.
mcp set_symbol '{"symbol":"BTC-USD"}'; mcp set_timeframe '{"timeframe":"1m"}'; sleep 15
read -r _ c0 _ <<<"$(rusage "$PID")"; sleep 60; read -r _ c1 _ <<<"$(rusage "$PID")"
btc=$(per "$c0" "$c1" 0.6)

# Another start, its window minimized after 20 s.
"$TC" stop $NAME >/dev/null; start CHARTIZER_WINDOW_STATE=minimized
sleep 80; read -r _ _ w0 <<<"$(rusage "$PID")"; sleep 120; read -r _ _ w1 <<<"$(rusage "$PID")"

over "launch to first chart (s)" "$launch" "${RES_MAX_LAUNCH_S:-6}"
over "memory after launch (MB)" "$mb_launch" "${RES_MAX_MB_LAUNCH:-220}"
over "memory after 20 symbols (MB)" "$mb_browse" "${RES_MAX_MB_BROWSE:-320}"
printf '  %-28s %s\n' "memory after ${MINUTES} min idle (MB)" "$mb_idle"
over "requests/min idle" "$req_min" "${RES_MAX_REQ_MIN:-40}"
over "wake-ups/s idle" "$wakes" "${RES_MAX_WAKES:-18}"
over "wake-ups/s minimized" "$(per "$w0" "$w1" 120)" "${RES_MAX_WAKES_MIN:-3}"
printf '  %-28s %s KB → %s KB\n' "cache: launch → browsed" "$cache0" "$cache1"
over "live BTC-USD 1m CPU (%)" "$btc" "${RES_MAX_BTC_CPU:-12}"
echo "  idle requests by path (whole run):"; sed 's/^/    /' "$OUT/hosts.txt"
exit $fail
