#!/bin/bash
# Test copies of the Mac app that keep everything they write inside this checkout and leave nothing under ~/Library.
#
#   scripts/test-copy.sh start <name> [app path] [-- KEY=VALUE ...]
#       Copies the app (default: dist/Chartizer.app from ./build.sh mac; builds nothing) to .test-copies/<name>/Chartizer.app
#       with bundle id local.chartizer.tc-<name>, signs it ad hoc, turns on AI control in its own prefs.json and
#       launches it hidden (CHARTIZER_HIDDEN=1) with CHARTIZER_DATA_DIR=.test-copies/<name>/data plus any KEY=VALUE
#       debug hooks. Prints its pid and control socket; drive it with
#       CHARTIZER_SOCKET=<socket> <app>/Contents/MacOS/chartizer-mcp (or the socket directly).
#   scripts/test-copy.sh run <name> [app path] [-- KEY=VALUE ...]
#       The same copy, but runs its binary in the foreground (stdout here, e.g. CHARTIZER_VALIDATE=1), then stops it.
#   scripts/test-copy.sh stop <name>
#       Quits the copy by pid, removes .test-copies/<name> and everything macOS created for exactly that bundle id
#       (~/Library/{Application Support,Caches,HTTPStorages,Preferences,Saved Application State,WebKit}, the
#       per-user cache / temp folders, its Launch Services record).
#   scripts/test-copy.sh clean
#       Stops every copy in .test-copies (folders with a bundle-id file; anything else there is left alone) and removes
#       ~/Library leftovers of tc- copies that aren't running.
#   scripts/test-copy.sh list
#
# Only bundle ids local.chartizer.tc-<name> are ever touched: never the installed app (local.chartizer).
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TC="$ROOT/.test-copies"
LIB="$HOME/Library"
PREFIX=local.chartizer.tc-

die() { echo "test-copy: $*" >&2; exit 1; }

check_name() {
  [[ "${1:-}" =~ ^[A-Za-z0-9][A-Za-z0-9-]{0,40}$ ]] || die "name must be letters, digits and '-' (got '${1:-}')"
}

bid_of() { echo "$PREFIX$1"; }

# pid of the copy's process (its executable lives under .test-copies/<name>), or nothing.
pid_of() {
  local exe="$TC/$1/Chartizer.app/Contents/MacOS/Chartizer"
  pgrep -f -x "$exe.*" 2>/dev/null | head -1 || true
}

socket_of() {
  local s="$TC/$1/data/control.sock"
  # sockaddr_un holds 104 bytes: a long checkout path gets a short socket in /tmp.
  if (( ${#s} >= 100 )); then s="/tmp/chartizer-$(bid_of "$1").sock"; fi
  echo "$s"
}

# Copies, re-identifies and signs the app; writes the copy's prefs.json. Sets APP, DATA, SOCK, BID.
prepare() {
  local name=$1 src=${2:-$ROOT/dist/Chartizer.app}
  [[ -d "$src/Contents/MacOS" ]] || die "no app at $src (run ./build.sh mac, or pass an app path)"
  BID=$(bid_of "$name")
  [[ -z "$(pid_of "$name")" ]] || die "$name is already running (scripts/test-copy.sh stop $name)"
  APP="$TC/$name/Chartizer.app"; DATA="$TC/$name/data"; SOCK=$(socket_of "$name")
  rm -rf "$APP"; mkdir -p "$TC/$name" "$DATA"
  ditto "$src" "$APP"
  /usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier $BID" "$APP/Contents/Info.plist"
  codesign --force -s - "$APP" 2>/dev/null
  [[ -f "$DATA/prefs.json" ]] || echo '{"aiControl":true}' > "$DATA/prefs.json"
  echo "$BID" > "$TC/$name/bundle-id"
}

# KEY=VALUE arguments after "--".
EXTRA=()
split_extra() {
  ARGS=()
  while (($#)); do
    if [[ "$1" == "--" ]]; then shift; EXTRA=("$@"); return; fi
    ARGS+=("$1"); shift
  done
}

start() {
  local name=$1; check_name "$name"
  prepare "$name" "${2:-}"
  local envs=(--env CHARTIZER_HIDDEN=1 --env "CHARTIZER_DATA_DIR=$DATA" --env "CHARTIZER_SOCKET=$SOCK")
  local kv; for kv in ${EXTRA[@]+"${EXTRA[@]}"}; do envs+=(--env "$kv"); done
  open -n -g -j "${envs[@]}" "$APP"
  local pid="" i
  for ((i = 0; i < 100; i++)); do pid=$(pid_of "$name"); [[ -n "$pid" ]] && break; sleep 0.1; done
  [[ -n "$pid" ]] || die "$name didn't start"
  echo "$pid" > "$TC/$name/pid"
  for ((i = 0; i < 150; i++)); do [[ -S "$SOCK" ]] && break; sleep 0.1; done
  [[ -S "$SOCK" ]] || echo "test-copy: warning: no control socket yet at $SOCK" >&2
  echo "pid $pid"
  echo "socket $SOCK"
  echo "bundle $BID"
}

run() {
  local name=$1; check_name "$name"
  prepare "$name" "${2:-}"
  local st=0
  env CHARTIZER_HIDDEN=1 "CHARTIZER_DATA_DIR=$DATA" "CHARTIZER_SOCKET=$SOCK" ${EXTRA[@]+"${EXTRA[@]}"} \
    "$APP/Contents/MacOS/Chartizer" || st=$?
  stop "$name"
  return $st
}

# Everything macOS keeps for one bundle id outside the checkout.
remove_library_entries() {
  local bid=$1
  [[ "$bid" == "$PREFIX"* && "$bid" != "local.chartizer" ]] || die "refusing to clean $bid"
  defaults delete "$bid" >/dev/null 2>&1 || true
  local cache tmp
  cache=$(getconf DARWIN_USER_CACHE_DIR 2>/dev/null || true); tmp=$(getconf DARWIN_USER_TEMP_DIR 2>/dev/null || true)
  local p
  for p in "$LIB/Application Support/$bid" "$LIB/Caches/$bid" "$LIB/HTTPStorages/$bid" "$LIB/HTTPStorages/$bid.binarycookies" \
           "$LIB/Preferences/$bid.plist" "$LIB/Saved Application State/$bid.savedState" "$LIB/WebKit/$bid" \
           ${cache:+"$cache$bid"} ${tmp:+"$tmp$bid"} ${tmp:+"${tmp}chartizer-cache-$bid"} "/tmp/chartizer-$bid.sock"; do
    [[ -e "$p" || -L "$p" ]] && rm -rf "$p"
  done
  return 0
}

stop() {
  local name=$1; check_name "$name"
  local bid; bid=$(bid_of "$name")
  local pid; pid=$(pid_of "$name")
  if [[ -n "$pid" ]]; then
    kill -TERM "$pid" 2>/dev/null || true
    local i; for ((i = 0; i < 100; i++)); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
    kill -0 "$pid" 2>/dev/null && kill -KILL "$pid" 2>/dev/null || true
    sleep 0.5   # let cfprefsd and the saved-state writer finish for this process
  fi
  local lsreg=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
  [[ -d "$TC/$name/Chartizer.app" && -x "$lsreg" ]] && "$lsreg" -u "$TC/$name/Chartizer.app" >/dev/null 2>&1 || true
  rm -rf "${TC:?}/$name"
  remove_library_entries "$bid"
  rmdir "$TC" 2>/dev/null || true
  echo "stopped $name ($bid)"
}

running_bid() { lsappinfo find "bundleid=$1" 2>/dev/null | grep -q ASN; }

clean() {
  local d
  if [[ -d "$TC" ]]; then
    # Only real copies (prepare writes bundle-id): other folders someone keeps here, such as evidence, stay.
    for d in "$TC"/*/; do [[ -f "${d}bundle-id" ]] && stop "$(basename "$d")"; done
  fi
  # Leftovers of copies whose folder is gone (only tc- ids, and only when no such app is running).
  local p bid
  for p in "$LIB/Application Support/$PREFIX"* "$LIB/Caches/$PREFIX"* "$LIB/HTTPStorages/$PREFIX"* \
           "$LIB/Preferences/$PREFIX"*.plist "$LIB/Saved Application State/$PREFIX"*.savedState "$LIB/WebKit/$PREFIX"*; do
    [[ -e "$p" ]] || continue
    bid=$(basename "$p"); bid=${bid%.plist}; bid=${bid%.savedState}; bid=${bid%.binarycookies}
    [[ "$bid" =~ ^local\.chartizer\.tc-[A-Za-z0-9-]+$ ]] || continue
    running_bid "$bid" && continue
    remove_library_entries "$bid"
  done
}

list() {
  [[ -d "$TC" ]] || return 0
  local d n; for d in "$TC"/*/; do [[ -f "${d}bundle-id" ]] || continue; n=$(basename "$d"); echo "$n pid=$(pid_of "$n") socket=$(socket_of "$n")"; done
}

cmd=${1:-}; shift || true
split_extra "$@"
set -- ${ARGS[@]+"${ARGS[@]}"}
case "$cmd" in
  start) (($# >= 1)) || die "usage: start <name> [app path] [-- KEY=VALUE ...]"; start "$@" ;;
  run)   (($# >= 1)) || die "usage: run <name> [app path] [-- KEY=VALUE ...]"; run "$@" ;;
  stop)  (($# == 1)) || die "usage: stop <name>"; stop "$1" ;;
  clean) clean ;;
  list)  list ;;
  *) sed -n '2,24p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
