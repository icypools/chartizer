#!/bin/bash
# Validates the working tree on this Mac and in the local Linux and Windows VMs before a push to main: the checks CI
# used to run on every push (.github/workflows), here instead. CI keeps the x86_64 builds and the release packages.
#   scripts/validate-local.sh [core] [mac] [ios] [linux] [windows] [android] [--quick] [--dry-run]
#   scripts/validate-local.sh --passed <old> <new>
# Without a name it checks only the apps whose files differ from origin/main (touches, below), all five when the core
# does, and of those only what hasn't passed yet. A part that passes in full on a committed tree is noted with its commit
# in the .git folder all worktrees share, and holds until a later commit touches it. --passed says whether everything
# that <old>..<new> touches has passed; scripts/hooks/pre-push asks it and refuses a push to main otherwise.
#     core     definition of done and the core's tests: all of them when the core changed, else those that read an app or
#              the README
#     mac      Swift tests, ./build.sh mac, size budget, the mouse (mac-gestures.py), the app through AI control
#              (app-check.py)
#     ios      ./build.sh ios sim, the iOS smoke test, the size budget, the gesture tests (ios-ui-tests.sh)
#     linux    the tree copied into the Ubuntu VM, ./build.sh linux, the app's own tests, scripts/linux-checks.sh (the app
#              through AI control, pictures)
#     windows  the tree copied into the Windows VM, ./build.sh windows, scripts/windows-checks.ps1 (the same there)
#     android  ./build.sh android, then apps/android/ci/feature-shots.sh on an emulator (needs the Android SDK)
#     mac to android also: launch time, memory and CPU against budgets (scripts/resource-check.sh)
#     --quick    builds and tests only: no pictures, no app driven through AI control, no iOS gesture tests, nothing
#                measured; not enough for main
#     --dry-run  only says what it would check
# Evidence (pictures, checks.txt, logs) goes to validate-out/<platform>/ (git-ignored). Exit 1 if any part failed.
# The VMs are UTM virtual machines reached over SSH; their names and SSH hosts (docs/vms.md sets them up):
#   CHARTIZER_LINUX_VM   (default "Chartizer Linux (Ubuntu 24.04)", SSH host CHARTIZER_LINUX_SSH, default chartizer-linux)
#   CHARTIZER_WINDOWS_VM (default "Chartizer Windows (11 ARM)",   SSH host CHARTIZER_WINDOWS_SSH, default chartizer-win)
# A stopped VM is started with utmctl and stopped again at the end. The VMs are ARM64: the x86_64 builds stay in CI.
cd "$(dirname "$0")/.." || exit 1
ROOT=$PWD
OUT=$ROOT/validate-out
QUICK=0
DRY=0
CORE_TESTS=(--workspace)
PASSED=$(git rev-parse --git-common-dir)/validated   # "<part> <commit>", the newest pass of each
parts=()
[[ ${1:-} != --passed || $# != 3 ]] || { ASKED=("$2" "$3"); set --; }
for a in "$@"; do
  case $a in
    --quick) QUICK=1 ;;
    --dry-run) DRY=1 ;;
    core|mac|ios|linux|windows|android) parts+=("$a") ;;
    *) echo "usage: scripts/validate-local.sh [core] [mac] [ios] [linux] [windows] [android] [--quick] [--dry-run], or --passed <old> <new>" >&2; exit 2 ;;
  esac
done

# What a changed file calls for: the apps built from it or checked by it. A file no line knows counts for all five.
touches() {
  case $1 in
    README.md) echo readme ;;
    ''|*.md|docs/*|LICENSE|.git*|apps/*/clean.sh|apps/shared/make_icon.py) ;;
    core/*/tests/*) echo core ;;
    core/*) echo core mac ios linux windows android ;;
    apps/apple/Sources/Chartizer/*|apps/apple/Tests/*|apps/apple/Resources/*|apps/apple/Package.swift|apps/apple/build.sh) echo mac ;;
    apps/apple/Sources/ChartizerMobile/*|apps/apple/ios/*|apps/apple/build-ios.sh) echo ios ;;
    apps/apple/*|scripts/build-rust-core.sh) echo mac ios ;;
    apps/linux/*|apps/shared/*|scripts/linux-checks.sh) echo linux ;;
    apps/windows/*|scripts/windows-checks*) echo windows ;;
    apps/android/*) echo android ;;
    scripts/app-check.py|scripts/net_log.py) echo mac linux windows ;;
    scripts/mac-gestures.*|scripts/test-copy.sh) echo mac ;;
    scripts/ios-*.sh) echo ios ;;
    scripts/*) ;;
    *) echo mac ios linux windows android ;;
  esac
}

# What the files that differ between two commits call for, or between one and the working tree.
calls_for() { # commit [commit]
  local files
  files=$(git -c core.quotePath=false diff --name-only --no-renames "$@" -- 2>/dev/null) || return 1
  # New files not added yet.
  [[ $# == 2 ]] || files+=$'\n'$(git -c core.quotePath=false ls-files -o --exclude-standard) || return 1
  echo " $(while IFS= read -r f; do touches "$f"; done <<< "$files" | tr '\n' ' ')"
}
# The core's part goes with any other: a few of its tests read the apps' code or the README.
needs() { [[ $2 == *" $1 "* || ( $1 == core && $2 == *[a-z]* ) ]]; } # part, what calls_for said
# The parts called for that haven't passed, or were touched again since. A pass on a commit unknown here doesn't count.
unpassed() { # what calls_for said, [commit, else the working tree]
  local p commit since
  for p in core mac ios linux windows android; do
    needs "$p" "$1" || continue
    commit=$(awk -v p="$p" '$1 == p { print $2 }' "$PASSED" 2>/dev/null)
    [[ -n $commit ]] && since=$(calls_for "$commit" ${2:+"$2"}) && ! needs "$p" "$since" && continue
    echo "$p"
  done
}

if [[ -n ${ASKED:-} ]]; then
  [[ ${ASKED[0]} == *[!0]* ]] || ASKED[0]=$(git hash-object -t tree /dev/null)   # a new branch: everything
  touched=$(calls_for "${ASKED[@]}") || { echo "Can't compare ${ASKED[0]} with ${ASKED[1]}: git fetch, then push again."; exit 1; }
  parts=($(unpassed "$touched" "${ASKED[1]}"))
  [[ ${#parts[@]} -gt 0 ]] || exit 0
  echo "Not checked as they are in ${ASKED[1]:0:8}: ${parts[*]}. With that commit checked out and nothing uncommitted, run"
  echo "  scripts/validate-local.sh"
  exit 1
fi
if [[ ${#parts[@]} == 0 ]]; then
  git fetch -q origin main 2>/dev/null || echo "note: origin/main not fetched; comparing with the last one known here" >&2
  base=$(git merge-base origin/main HEAD) || { echo "error: no origin/main to compare with; name what to check" >&2; exit 2; }
  touched=$(calls_for "$base") || exit 2
  parts=($(unpassed "$touched"))
  [[ $touched == *" core "* ]] || CORE_TESTS=(-p chartizer-ffi --test app_calls -p chartizer-data --test broker -p chartizer-core --test readme)
  if [[ ${#parts[@]} == 0 ]]; then
    if [[ $touched == *[a-z]* ]]; then echo "Nothing to check: what differs from origin/main has passed."
    else echo "Nothing to check: what differs from origin/main touches no app."; fi
    exit 0
  fi
  echo "Checking what differs from origin/main: ${parts[*]}"
fi
[[ $DRY == 0 ]] || { echo "Would check: ${parts[*]}"; exit 0; }
LINUX_VM=${CHARTIZER_LINUX_VM:-Chartizer Linux (Ubuntu 24.04)}; LINUX_SSH=${CHARTIZER_LINUX_SSH:-chartizer-linux}
WIN_VM=${CHARTIZER_WINDOWS_VM:-Chartizer Windows (11 ARM)}; WIN_SSH=${CHARTIZER_WINDOWS_SSH:-chartizer-win}
mkdir -p "$OUT"
declare -a results
started_vms=()
result() { results+=("$1"); echo "== $1"; }
log() { echo "-- $*"; }

# The tracked and new (not ignored) files of the working tree, so a VM builds exactly what is here.
# What the last run copied goes first, but not what was built: a file deleted here would be compiled there.
# COPYFILE_DISABLE: no macOS ._ (AppleDouble) files in the archive (the XAML compiler reads ._App.xaml as XAML).
tree_tar() { git ls-files -z -co --exclude-standard | COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata --null -czf - -T -; }

vm_up() { # name, ssh host: started if stopped, then waits for SSH (3 min)
  local name=$1 host=$2
  # Out of sight UTM is slowed by macOS (App Nap), its VMs to a third of their speed. (utmctl would open it without that.)
  if ! pgrep -x UTM >/dev/null; then open -g -a UTM --args -NSAppSleepDisabled YES && sleep 5
  elif ! pgrep -qf 'UTM -NSAppSleepDisabled YES'; then log "UTM is open with App Nap: its VMs may be slow (docs/vms.md)"; fi
  if command -v utmctl >/dev/null && utmctl status "$name" 2>/dev/null | grep -q stopped; then
    log "starting VM $name"; utmctl start "$name" && started_vms+=("$host")
  fi
  for _ in $(seq 60); do ssh -o ConnectTimeout=3 -o BatchMode=yes "$host" exit 2>/dev/null && return 0; sleep 3; done
  echo "error: no SSH to $host (VM \"$name\"): see docs/vms.md" >&2; return 1
}

skipped() { # an app-check.py's checks.txt: what it left out because a source was down
  sed -n 's/^SKIP /; skipped /p' "$1" 2>/dev/null | tr -d '\n'
}

resources() { # part, and what resource-check.sh wants to know: launch time, memory, CPU
  [[ $QUICK == 1 ]] || scripts/resource-check.sh "$@" > "$OUT/$1/resources.log" 2>&1 \
    || { result "$1: FAIL launch time, memory or CPU (validate-out/$1/resources.log)"; return 1; }
}

run_core() {
  local o=$OUT/core; rm -rf "$o"; mkdir -p "$o"
  scripts/check-dod.sh > "$o/dod.log" 2>&1 || { result "core: FAIL definition of done (validate-out/core/dod.log)"; return 1; }
  (cd core && cargo test "${CORE_TESTS[@]}") > "$o/cargo-test.log" 2>&1 || { result "core: FAIL cargo test (validate-out/core/cargo-test.log)"; return 1; }
  result "core: ok"
}

run_mac() {
  local o=$OUT/mac; rm -rf "$o"; mkdir -p "$o"
  scripts/build-rust-core.sh macos > "$o/rust-core.log" 2>&1 || { result "mac: FAIL Rust core (validate-out/mac/rust-core.log)"; return 1; }
  CHARTIZER_DATA_DIR=$(mktemp -d) TZ=America/New_York swift test --package-path apps/apple > "$o/swift-test.log" 2>&1 || { result "mac: FAIL Swift tests (validate-out/mac/swift-test.log)"; return 1; }
  ./build.sh mac > "$o/build.log" 2>&1 || { result "mac: FAIL build (validate-out/mac/build.log)"; return 1; }
  scripts/size-budget.sh dist/Chartizer.app > "$o/size.log" 2>&1 || { result "mac: FAIL size budget (validate-out/mac/size.log)"; return 1; }
  scripts/mac-gestures.py > "$o/gestures.log" 2>&1 || { result "mac: FAIL the mouse (validate-out/mac/gestures.log)"; return 1; }
  resources mac || return 1
  if [[ $QUICK == 0 ]]; then
    scripts/app-check.py "$o/app" mac > "$o/app.log" 2>&1 || { result "mac: FAIL the app check (validate-out/mac/app.log)"; return 1; }
  fi
  result "mac: ok$(skipped "$o/app/checks.txt")"
}

run_ios() {
  local o=$OUT/ios; rm -rf "$o"; mkdir -p "$o"
  ./build.sh ios sim > "$o/build.log" 2>&1 || { result "ios: FAIL build (validate-out/ios/build.log)"; return 1; }
  local dt; dt=$(xcrun simctl list devicetypes | grep -o '^iPhone [0-9]* Pro (' | sort -V | tail -1 | sed 's/ ($//')
  SKIP_BUILD=1 KEEP_SCREENS="$o/screens" scripts/ios-smoke.sh "$dt" > "$o/smoke.log" 2>&1 \
    || { result "ios: FAIL smoke test (validate-out/ios/smoke.log)"; return 1; }
  { ./build.sh ios && scripts/size-budget.sh dist/Chartizer-iOS.ipa; } > "$o/size.log" 2>&1 || { result "ios: FAIL size budget (validate-out/ios/size.log)"; return 1; }
  resources ios || return 1
  if [[ $QUICK == 0 ]]; then
    SHOTS="$o/gestures" scripts/ios-ui-tests.sh "$dt" > "$o/gestures.log" 2>&1 || { result "ios: FAIL gesture tests (validate-out/ios/gestures.log)"; return 1; }
  fi
  result "ios: ok"
}

run_linux() {
  local o=$OUT/linux; rm -rf "$o"; mkdir -p "$o"
  vm_up "$LINUX_VM" "$LINUX_SSH" || { result "linux: FAIL no VM"; return 1; }
  log "copying the tree into $LINUX_SSH:chartizer-validate"
  tree_tar | ssh "$LINUX_SSH" 'mkdir -p ~/chartizer-validate && find ~/chartizer-validate -type f -not -path "*/target/*" -delete && tar -xzf - -C ~/chartizer-validate' \
    || { result "linux: FAIL copy"; return 1; }
  ssh "$LINUX_SSH" 'source ~/.cargo/env && cd ~/chartizer-validate && ./build.sh linux' > "$o/build.log" 2>&1 \
    || { result "linux: FAIL build (validate-out/linux/build.log)"; return 1; }
  ssh "$LINUX_SSH" 'source ~/.cargo/env && cd ~/chartizer-validate/apps/linux && cargo test --release' > "$o/test.log" 2>&1 \
    || { result "linux: FAIL the app's tests (validate-out/linux/test.log)"; return 1; }
  ssh "$LINUX_SSH" 'cd ~/chartizer-validate && scripts/size-budget.sh apps/linux/target/release/chartizer' > "$o/size.log" 2>&1 \
    || { result "linux: FAIL size budget (validate-out/linux/size.log)"; return 1; }
  if [[ $QUICK == 0 ]]; then
    ssh "$LINUX_SSH" 'cd ~/chartizer-validate && scripts/linux-checks.sh all' < /dev/null > "$o/checks.log" 2>&1; local st=$?
    ssh "$LINUX_SSH" 'cd ~/chartizer-validate/apps/linux && tar -czf - shots 2>/dev/null' | tar -xzf - -C "$o" 2>/dev/null
    [[ $st == 0 ]] || { result "linux: FAIL checks (validate-out/linux/checks.log)"; return 1; }
    # A panic in a GTK callback leaves the window open, so the shots alone don't fail.
    ! grep -q "panicked at" "$o/checks.log" || { result "linux: FAIL the app panicked (validate-out/linux/checks.log)"; return 1; }
  fi
  resources linux "$LINUX_SSH" || return 1
  result "linux: ok (ARM64)$(skipped "$o/shots/app/checks.txt")"
}

run_windows() {
  local o=$OUT/windows; rm -rf "$o"; mkdir -p "$o"
  vm_up "$WIN_VM" "$WIN_SSH" || { result "windows: FAIL no VM"; return 1; }
  log "copying the tree into $WIN_SSH:C:/Users/dev/chartizer-validate"
  ssh "$WIN_SSH" 'New-Item -ItemType Directory -Force $HOME\chartizer-validate | Out-Null; Get-ChildItem $HOME\chartizer-validate -Recurse -File -Force | Where-Object FullName -notmatch "\\(target|bin|obj)\\" | Remove-Item -Force' >/dev/null
  tree_tar > "$o/tree.tgz" && scp -q "$o/tree.tgz" "$WIN_SSH:chartizer-validate/tree.tgz" && rm "$o/tree.tgz" \
    && ssh "$WIN_SSH" 'cd $HOME\chartizer-validate; tar -xzf tree.tgz; Remove-Item tree.tgz' >/dev/null || { result "windows: FAIL copy"; return 1; }
  # Git Bash runs build.sh; ARM64 here (CHARTIZER_WINDOWS_PLATFORM), x64 in CI.
  ssh "$WIN_SSH" 'cd $HOME\chartizer-validate; cmd /c scripts\windows-checks\build-arm64.cmd; exit $LASTEXITCODE' > "$o/build.log" 2>&1 \
    || { result "windows: FAIL build (validate-out/windows/build.log)"; return 1; }
  local kb; kb=$(ssh "$WIN_SSH" '[int]((Get-ChildItem -Recurse -File $HOME\chartizer-validate\apps\windows\Chartizer\bin\app | Measure-Object Length -Sum).Sum / 1KB)' | tr -dc 0-9)
  scripts/size-budget.sh "${kb:-x}" > "$o/size.log" 2>&1 || { result "windows: FAIL size budget (validate-out/windows/size.log)"; return 1; }
  if [[ $QUICK == 0 ]]; then
    # Interactive: the app needs the signed-in desktop, so the checks run as a scheduled task in the dev session.
    # The app step waits there for the checks.txt of scripts/app-check.py, which runs here: the VM has no Python.
    ssh "$WIN_SSH" 'cd $HOME\chartizer-validate; powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-checks\run-interactive.ps1' > "$o/checks.log" 2>&1 & local checks=$!
    ssh "$WIN_SSH" 'for ($i = 0; $i -lt 120 -and -not (Test-Path "\\.\pipe\chartizer-control-$env:USERNAME"); $i++) { Start-Sleep 1 }; Start-Sleep 5; New-Item -ItemType Directory -Force $HOME\chartizer-validate\apps\windows\Chartizer\shots\app | Out-Null'
    CHARTIZER_NET_LOG='chartizer-validate\apps\windows\Chartizer\shots\net.log' scripts/app-check.py "$o/app" ssh "$WIN_SSH" 'chartizer-validate\core\target\release\chartizer-mcp.exe' > "$o/app.log" 2>&1
    mkdir -p "$o/app"; [[ -f $o/app/checks.txt ]] || echo "FAIL the app check ended early (app.log)" > "$o/app/checks.txt"
    scp -q "$o/app/checks.txt" "$WIN_SSH:chartizer-validate/apps/windows/Chartizer/shots/app/checks.txt"
    wait $checks; local st=$?
    scp -q -r "$WIN_SSH:chartizer-validate/apps/windows/Chartizer/shots" "$o/" 2>/dev/null
    [[ $st == 0 ]] || { result "windows: FAIL checks (validate-out/windows/checks.log)"; return 1; }
  fi
  resources windows "$WIN_SSH" || return 1
  result "windows: ok (ARM64)$(skipped "$o/app/checks.txt")"
}

run_android() {
  local o=$OUT/android; rm -rf "$o"; mkdir -p "$o"
  local sdk=${ANDROID_HOME:-$HOME/Library/Android/sdk}
  # Homebrew's command-line tools, when Android Studio's SDK isn't there.
  [[ -x $sdk/emulator/emulator || -n ${ANDROID_HOME:-} ]] || sdk=/opt/homebrew/share/android-commandlinetools
  if [[ ! -x $sdk/emulator/emulator || ! -x $sdk/platform-tools/adb ]]; then
    result "android: FAIL no Android SDK with an emulator in $sdk"; return 1
  fi
  export ANDROID_HOME=$sdk PATH=$sdk/platform-tools:$sdk/emulator:$PATH
  ./build.sh android > "$o/build.log" 2>&1 || { result "android: FAIL build (validate-out/android/build.log)"; return 1; }
  scripts/size-budget.sh apps/android/app/build/outputs/apk/release/app-release.apk > "$o/size.log" 2>&1 || { result "android: FAIL size budget (validate-out/android/size.log)"; return 1; }
  if [[ $QUICK == 0 ]]; then
    local avd=${CHARTIZER_AVD:-$(emulator -list-avds | head -1)}
    [[ -n $avd ]] || { result "android: FAIL no emulator (AVD) set up"; return 1; }
    emulator -avd "$avd" -no-window -no-snapshot -noaudio -no-boot-anim > "$o/emulator.log" 2>&1 & local emu=$!
    adb wait-for-device; until [[ $(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r') == 1 ]]; do sleep 2; done
    local ok=1; mkdir -p apps/android/shots
    { adb install -r apps/android/app/build/outputs/apk/release/app-release.apk > "$o/install.log" 2>&1 \
      && adb shell settings put global hide_error_dialogs 1 && bash apps/android/ci/feature-shots.sh > "$o/shots.log" 2>&1; } \
      || { result "android: FAIL install or shots (validate-out/android/install.log, shots.log)"; ok=0; }
    [[ $ok == 0 ]] || resources android || ok=0
    mv apps/android/shots "$o/shots"; adb emu kill >/dev/null 2>&1; wait $emu 2>/dev/null
    [[ $ok == 1 ]] || return 1
  fi
  result "android: ok"
}

status=0
committed() { [[ -z $(git status --porcelain) ]] && git rev-parse HEAD; }   # empty with uncommitted changes
for p in "${parts[@]}"; do
  commit=$(committed)
  "run_$p" || { status=1; continue; }
  if [[ $QUICK == 1 || -z $commit || $(committed) != "$commit" ]]; then log "$p: not noted as passed for main (--quick or uncommitted changes)"; continue; fi
  { grep -v "^$p " "$PASSED" 2>/dev/null; echo "$p $commit"; } > "$PASSED.new" && mv "$PASSED.new" "$PASSED"
done
# Shut down from inside, as idle-vms.sh does: utmctl's stop cuts the power, which left a just built app unreadable.
for host in "${started_vms[@]}"; do
  log "shutting down $host"
  if [[ $host == "$LINUX_SSH" ]]; then ssh "$host" 'sudo -n systemctl poweroff'; else ssh "$host" 'shutdown /s /f /t 0'; fi >/dev/null 2>&1
done
echo; echo "Local validation ($(git rev-parse --short HEAD)$(git diff --quiet || echo ', with uncommitted changes')):"
printf '  %s\n' "${results[@]}"
exit $status
