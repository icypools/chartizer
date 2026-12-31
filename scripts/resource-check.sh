#!/bin/bash
# What a built app costs to run, the same way on the five platforms: launch to the first chart, memory after launch and
# after being left alone, CPU while left alone (AAPL daily and the shipped watchlist, shown). On the Mac also memory after
# browsing 20 symbols, requests a minute, wake-ups a second (shown, then minimized) and the CPU of a live BTC-USD 1m chart.
# scripts/validate-local.sh runs it on each app it checks; not in CI, whose shared runners are too noisy.
#
#   scripts/resource-check.sh mac [app, default dist/Chartizer.app]    in a hidden test copy (scripts/test-copy.sh)
#   scripts/resource-check.sh ios [simulator app, default dist/Chartizer-iOS-sim.app]    on a throwaway simulator
#   scripts/resource-check.sh linux|windows <ssh host>    what validate-local.sh built in the VM, on a screen of its own
#                                                         (Xvfb) or the signed-in desktop
#   scripts/resource-check.sh android                     the app installed on the running emulator
#   RES_ENV="KEY=VALUE …" passes more debug hooks (not on Android).
#
# Exit 1 when the app quits or doesn't start, or a number is over its budget (below) twice: one over is measured again.
# With no data coming in (most requests of that time failed) what depends on it says "not measured" and doesn't fail.
# Memory is what each system's own monitor shows: phys_footprint, Pss, private bytes. Launch ends at the first chart frame
# with bars (CHARTIZER_PAINT_LOG); where only the settled app can be told (CHARTIZER_READY, ci_ready) that is 1.5 to 2 s
# later. Uses CHARTIZER_NET_LOG (every request the core sends) and on the Mac CHARTIZER_PUSH_EVERY (the hidden copy's own
# timer, slowed).
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
ROOT=$PWD
P=${1:-}; ARG=${2:-}
IDLE=90   # seconds left alone; five minutes on the Mac, whose requests come in rounds of 17 every 30 s
# Budgets, and what they leave room over: three runs of each on 2026-12-31, the market open (the VMs and the emulator
# swing more). A first start after a build took 17 s on Windows; the second measurement is for that.
#   launch (s), memory after launch and left alone (MB), CPU left alone (%)
case $P in
  mac) MAX_LAUNCH=6 MAX_MB=220 MAX_MB_IDLE=260 MAX_CPU=10; IDLE=300 ;;    # 1.0-1.4, 147-157, 134-195, 4.0-5.2
  ios) MAX_LAUNCH=10 MAX_MB=60 MAX_MB_IDLE=60 MAX_CPU=3 ;;                # 2.0-4.8, 32-40, 39, 0.5-0.6
  linux) MAX_LAUNCH=6 MAX_MB=260 MAX_MB_IDLE=260 MAX_CPU=20 ;;            # 2.1-2.4, 179-186, 180-187, 11.1-11.8
  windows) MAX_LAUNCH=8 MAX_MB=160 MAX_MB_IDLE=150 MAX_CPU=30 ;;          # 2.7, 107-110, 96-97, 15.4-19.5
  android) MAX_LAUNCH=10 MAX_MB=90 MAX_MB_IDLE=90 MAX_CPU=3 ;;            # 3.4-4.4, 54-61, 56-58, 0.4
  *) echo "usage: scripts/resource-check.sh mac [app] | ios [app] | linux <ssh host> | windows <ssh host> | android" >&2; exit 2 ;;
esac
TMP=$(mktemp -d)
NET=$TMP/net.log; FIRST=$TMP/first; PID=""
after() { :; }   # what a platform tidies after its last stop
halt() { [[ -z $PID ]] || stop >/dev/null 2>&1; PID=""; }
trap 'halt; after >/dev/null 2>&1; rm -rf "${TMP:?}"' EXIT
die() { echo "FAIL $P: $*"; exit 1; }
calc() { awk "BEGIN { printf \"%.${2:-1}f\", $1 }"; }

# Each platform: start (hooks as KEY=VALUE; sets PID and T0, the start in seconds since 1970), sample ("<MB> <CPU
# seconds> <wake-ups>", nothing once the app has quit), first (when the first chart was there, or nothing), pull (brings
# the request log to $NET), stop (called once for each start).
pull() { :; }
first() { cat "$FIRST" 2>/dev/null; }
rusage() { # of a process of this Mac: phys_footprint, CPU, wake-ups (proc_pid_rusage), and its start (proc_pidinfo)
  python3 -I - "$PID" <<'PY' 2>/dev/null
import ctypes, sys
lib = ctypes.CDLL('/usr/lib/libproc.dylib')
class TB(ctypes.Structure): _fields_ = [('numer', ctypes.c_uint32), ('denom', ctypes.c_uint32)]
tb = TB(); ctypes.CDLL('/usr/lib/libSystem.dylib').mach_timebase_info(ctypes.byref(tb))
buf = (ctypes.c_uint64 * 40)()
bsd = (ctypes.c_uint64 * 17)()   # struct proc_bsdinfo: pbi_start_tvsec, _tvusec are the last two
if lib.proc_pid_rusage(int(sys.argv[1]), 2, buf) or lib.proc_pidinfo(int(sys.argv[1]), 3, ctypes.c_uint64(0), bsd, 136) < 136: sys.exit(1)
print(f"{buf[9] / 1048576:.1f} {(buf[2] + buf[3]) * tb.numer / tb.denom / 1e9:.3f} {buf[4] + buf[5]} {bsd[15] + bsd[16] / 1e6:.3f}")
PY
}
case $P in
  mac)
    APP=${ARG:-dist/Chartizer.app}; NAME=res-check; TC=$ROOT/scripts/test-copy.sh
    start() {
      "$TC" start $NAME "$APP" -- CHARTIZER_PUSH_EVERY=5 CHARTIZER_PAINT_LOG="$FIRST" "$@" > "$TMP/copy" || return 1
      PID=$(awk '$1 == "pid" { print $2 }' "$TMP/copy"); SOCK=$(awk '$1 == "socket" { print $2 }' "$TMP/copy")
      T0=$(rusage | cut -d' ' -f4)
      osascript -e "tell application id \"local.chartizer.tc-$NAME\" to reopen" >/dev/null
    }
    sample() { rusage; }
    stop() { "$TC" stop $NAME; }
    after() { stop; }   # a copy that didn't start
    mcp() { # tool json
      printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"resource-check","version":"1"}}}' \
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$2}}" \
        | CHARTIZER_SOCKET="$SOCK" "$ROOT/.test-copies/$NAME/Chartizer.app/Contents/MacOS/chartizer-mcp" >/dev/null 2>&1
    } ;;
  ios)
    APP=${ARG:-dist/Chartizer-iOS-sim.app}; ID=io.github.icypools.chartizer
    [[ -d $APP ]] || die "no $APP (./build.sh ios sim)"
    SIM=$(xcrun simctl create chartizer-resources \
      "$(xcrun simctl list devicetypes | grep -o '^iPhone [0-9]* Pro (' | sort -V | tail -1 | sed 's/ ($//')" \
      "$(xcrun simctl list runtimes | grep -o 'com.apple.CoreSimulator.SimRuntime.iOS-[0-9-]*' | tail -1)") || die "no simulator"
    after() { xcrun simctl shutdown "$SIM"; xcrun simctl delete "$SIM"; }
    xcrun simctl boot "$SIM" && xcrun simctl bootstatus "$SIM" -b >/dev/null && xcrun simctl install "$SIM" "$APP" || die "the simulator didn't start"
    sleep 45   # what a new simulator does by itself at first
    start() {
      local d kv; d=$(mktemp -d "$(xcrun simctl get_app_container "$SIM" $ID data)/Documents/run.XXXX") || return 1
      NET=$d/net.log; FIRST=$d/first
      PID=$(for kv in CHARTIZER_TAB=chart CHARTIZER_DATA_DIR="$d" "$@" CHARTIZER_PAINT_LOG="$FIRST" CHARTIZER_NET_LOG="$NET"; do export "SIMCTL_CHILD_$kv"; done
        xcrun simctl launch --terminate-running-process "$SIM" $ID | awk '{ print $2 }')
      T0=$(rusage | cut -d' ' -f4)
    }
    sample() { rusage; }
    stop() { xcrun simctl terminate "$SIM" $ID; } ;;
  linux)
    HOST=${ARG:?ssh host}
    # No session bus: under one without a desktop the app waits two minutes for the keyring (linux-checks.sh). The folder
    # of a run stays in the VM's /tmp, which a restart empties.
    start() {
      ssh "$HOST" bash -s -- "$@" > "$TMP/started" <<'SH'
cd ~/chartizer-validate || exit 1
d=$(mktemp -d /tmp/chartizer-resources.XXXX)
pgrep -x Xvfb >/dev/null || { setsid Xvfb :78 -screen 0 1440x900x24 </dev/null >/dev/null 2>&1 & sleep 1; }
t=$(date +%s.%N)
setsid env -u WAYLAND_DISPLAY DISPLAY=:78 GDK_BACKEND=x11 GSK_RENDERER=cairo NO_AT_BRIDGE=1 GTK_A11Y=none \
  DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent XDG_CONFIG_HOME=$d XDG_CACHE_HOME=$d/cache "$@" CHARTIZER_READY=$d/first CHARTIZER_NET_LOG=$d/net.log \
  apps/linux/target/release/chartizer </dev/null >"$d/out" 2>&1 &
sleep 2; echo "$(pgrep -n -f '^apps/linux/target/release/chartizer') $t $d"
SH
      read -r PID T0 AT < "$TMP/started"
    }
    first() { ssh "$HOST" "stat -c %.Y $AT/first" 2>/dev/null; }
    pull() { ssh "$HOST" "cat $AT/net.log" > "$NET" 2>/dev/null; }
    sample() { ssh "$HOST" "awk '/^Pss:/ { printf \"%.1f \", \$2 / 1024 }' /proc/$PID/smaps_rollup && awk '{ print (\$14 + \$15) / 100 }' /proc/$PID/stat"; }
    stop() { ssh "$HOST" "kill $PID"; }
    after() { ssh "$HOST" 'pkill -f "^Xvfb :78"'; } ;;
  windows)
    HOST=${ARG:?ssh host}
    ps1() { # a line that sets variables; the script on stdin. Encoded, so that no shell on the way reads it.
      ssh -n "$HOST" "powershell -NoProfile -OutputFormat Text -EncodedCommand $({ echo "\$ProgressPreference = 'SilentlyContinue'; $1"; cat; } | iconv -t UTF-16LE | base64 | tr -d '\n')" 2>/dev/null | tr -d '\r'
    }
    # A task in the signed-in session: over SSH a process has no desktop. The account's own settings wait in the run's
    # folder (in the VM's Temp) meanwhile.
    start() {
      ps1 "\$hooks = '$*'" > "$TMP/started" <<'PS'
$dir = Join-Path $env:TEMP "chartizer-resources-$(Get-Random)"; $data = "$env:APPDATA\Chartizer"
New-Item -ItemType Directory $dir | Out-Null
if (Test-Path $data) { Move-Item $data "$dir\own" }
@('@echo off') + ($hooks -split ' ' | ForEach-Object { "set $_" }) + "set CHARTIZER_READY=$dir\first" + "set CHARTIZER_NET_LOG=$dir\net.log" + "start `"`" `"$HOME\chartizer-validate\apps\windows\Chartizer\bin\app\Chartizer.exe`"" | Set-Content "$dir\start.cmd"
$action = New-ScheduledTaskAction -Execute cmd.exe -Argument "/c `"$dir\start.cmd`""
$principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
Register-ScheduledTask -TaskName ChartizerResources -Action $action -Principal $principal -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskName ChartizerResources
for ($i = 0; $i -lt 60 -and -not ($p = Get-Process Chartizer -ErrorAction SilentlyContinue | Select-Object -First 1); $i++) { Start-Sleep -Milliseconds 500 }
if ($p) { "$($p.Id) $(([DateTimeOffset]$p.StartTime).ToUnixTimeMilliseconds() / 1000) $dir" } else { "0 0 $dir" }
PS
      read -r PID T0 AT < "$TMP/started"
    }
    first() { ps1 "\$f = '$AT\\first'" <<<'if (Test-Path $f) { ([DateTimeOffset](Get-Item $f).LastWriteTime).ToUnixTimeMilliseconds() / 1000 }'; }
    pull() { ps1 "\$f = '$AT\\net.log'" <<<'Get-Content $f' > "$NET"; }
    sample() { ps1 "\$p = Get-Process -Id $PID" <<<'if ($p) { "$([math]::Round($p.PrivateMemorySize64 / 1MB, 1)) $($p.CPU)" }'; }
    stop() { # and the account's own settings back
      ps1 "\$id = $PID; \$dir = '$AT'" <<'PS'
if ($id) { Stop-Process -Id $id -Force; Start-Sleep 1 }
$data = "$env:APPDATA\Chartizer"
if (Test-Path $data) { Move-Item $data "$dir\used" }
if (Test-Path "$dir\own") { Move-Item "$dir\own" $data }
Unregister-ScheduledTask -TaskName ChartizerResources -Confirm:$false
PS
    } ;;
  android)
    ID=io.github.chartizer; TAG=""
    adb root >/dev/null 2>&1; adb wait-for-device
    start() { # (the hooks are extras here)
      TAG=resources-$RANDOM
      adb shell pm clear $ID >/dev/null
      T0=$(adb shell date +%s.%N | tr -d '\r')
      adb shell am start -W -n $ID/.MainActivity --es ci_ready $TAG --es net_log 1 --es symbol AAPL --es interval D >/dev/null
      PID=$(adb shell pidof $ID | tr -d '\r')
    }
    first() { adb logcat -d -v epoch -s ChartizerCI:I | grep -wF "ready $TAG" | awk '{ print $1; exit }'; }
    pull() { adb shell cat /data/data/$ID/files/net.log > "$NET" 2>/dev/null; }
    sample() {
      echo "$(adb shell dumpsys meminfo "$PID" | awk '/TOTAL PSS:/ { printf "%.1f", $3 / 1024 }') $(adb shell cat /proc/"$PID"/stat | awk '{ print ($14 + $15) / 100 }')"
    }
    stop() { adb shell am force-stop $ID; } ;;
esac

look() { read -r MB CPU WAKES _ <<<"$(sample 2>/dev/null)"; [[ -n ${CPU:-} ]] || die "the app quit"; }
note() { printf '%s|%s|%s\n' "$1" "$2" "$3" >> "$TMP/pass$n"; }   # name, value ("" when there was no data), budget
sent() { pull; if [[ -f $NET ]]; then wc -l < "$NET" | tr -d ' '; else echo 0; fi; }
# Whether data came in since that line of the request log: most requests were answered, or none was needed.
fed() { awk -v from="$1" 'NR > from { all++; if ($(NF - 1) >= 200 && $(NF - 1) < 400) ok++ } END { exit !(ok >= all * 0.7) }' "$NET" 2>/dev/null; }

measure() { # pass
  n=$1
  : > "$NET"; : > "$FIRST"
  local at="" c0 w0="" r0 r1 s
  # shellcheck disable=SC2086
  start CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D CHARTIZER_NET_LOG="$NET" CHARTIZER_WINDOW_STATE=shown ${RES_ENV:-} \
    && [[ ${PID:-0} != 0 ]] || die "the app didn't start"
  for _ in $(seq 120); do at=$(first); [[ -z $at ]] || break; sleep 0.5; done
  look; sleep 20; look; sent >/dev/null
  if ! fed 0; then note "launch to first chart (s)" "" $MAX_LAUNCH
  elif [[ -z $at ]]; then note "launch to first chart (s)" 60 $MAX_LAUNCH
  else note "launch to first chart (s)" "$(calc "$at - $T0" 2)" $MAX_LAUNCH; fi
  note "memory after launch (MB)" "$MB" $MAX_MB

  if [[ $P == mac ]]; then
    for s in MSFT NVDA AMZN GOOGL META TSLA SPY QQQ IWM ^GSPC ^VIX GC=F CL=F EURUSD=X BTC-USD ETH-USD JPM V XOM AAPL; do
      mcp set_symbol "{\"symbol\":\"$s\"}"; sleep 3
    done
    sleep 10; look; note "memory after 20 symbols (MB)" "$MB" 320
  fi

  sleep 30; r0=$(sent); look; c0=$CPU w0=${WAKES:-}
  sleep $IDLE; look; r1=$(sent)
  v() { if fed "$r0"; then calc "$1"; fi; }
  note "memory left alone (MB)" "$MB" $MAX_MB_IDLE
  note "CPU left alone (%)" "$(v "($CPU - $c0) / $IDLE * 100")" $MAX_CPU
  if [[ $P == mac ]]; then
    # The default watchlist's 16 quotes twice a minute while their markets are open, and the chart's bars.
    note "requests/min left alone" "$(v "($r1 - $r0) / $IDLE * 60")" 40
    # 3 without coins in the list; the rest is every trade of its two and their flashes.
    note "wake-ups/s left alone" "$(v "($WAKES - $w0) / $IDLE")" 18
    mcp set_symbol '{"symbol":"BTC-USD"}'; mcp set_timeframe '{"timeframe":"1m"}'; sleep 15
    r0=$(sent); look; c0=$CPU; sleep 60; look
    note "CPU, live BTC-USD 1m (%)" "$(v "($CPU - $c0) / 60 * 100")" 12
    # Another start, its window minimized after 20 s.
    halt; : > "$NET"
    # shellcheck disable=SC2086
    start CHARTIZER_SYMBOL=AAPL CHARTIZER_INTERVAL=D CHARTIZER_NET_LOG="$NET" CHARTIZER_WINDOW_STATE=minimized ${RES_ENV:-} || die "the app didn't start again"
    sleep 50; r0=$(sent); look; w0=$WAKES; sleep 60; look
    note "wake-ups/s minimized" "$(v "($WAKES - $w0) / 60")" 3
  fi
  halt; sleep 2
}
over() { awk -F'|' '$2 != "" && $2 + 0 > $3 + 0 { o = 1 } END { exit !o }' "$TMP/pass$1"; }

measure 1
echo "resources, $P:"
if over 1; then echo "  (over a budget, so measured again)"; measure 2; else cp "$TMP/pass1" "$TMP/pass2"; fi
paste -d'|' "$TMP/pass1" "$TMP/pass2" | awk -F'|' '
  function said(v) { return v == "" ? "not measured (no data came in)" : v }
  { a = $2 != "" && $2 + 0 > $3 + 0; b = $5 != "" && $5 + 0 > $3 + 0
    printf "  %-30s %s (budget %s)%s\n", $1, said($2) ($2 != $5 ? ", then " said($5) : ""), $3, a && b ? " OVER" : ""
    if (a && b) bad = 1 }
  END { exit bad }'
