#!/bin/bash
# Keeps build caches from growing without limit. Run by a scheduled job (scripts/auto-clean-install.sh sets it up on
# the Mac and in the Linux VM; the Windows VM runs scripts/auto-clean.ps1), or by hand: scripts/auto-clean.sh [--dry-run]
#
# For each Chartizer checkout on this machine (the git worktrees of this repository; in the Linux VM, every folder in
# $HOME holding a copy of the repository; on the Mac also clones and target folders in Claude's scratch folders):
#   - untouched for CHARTIZER_STALE_DAYS (default 3): all its build output goes (./clean.sh all)
#   - otherwise, once core/target passes CHARTIZER_TARGET_CAP_GB (default 4): the debug builds go (core/target/debug,
#     core/target/<triple>/debug, apps/linux/target/debug); release builds stay, so installs stay quick
# On the Mac, also: Xcode DerivedData folders untouched for 3 days, simulators whose runtime is gone, leftover
# chartizer-* test simulators, shut-down simulators over 2 GB unused for 3 days (erased), simulator runtimes not
# used for 30 days, Homebrew downloads older than a week and, while the Android emulator is stopped,
# its AVD snapshots. Never touches sources, settings, VM disks or anything a running build is using: if cargo,
# rustc, xcodebuild, swift-build or Gradle is busy, the run waits up to CHARTIZER_WAIT_MIN minutes (default 90) for a gap,
# then leaves it to the next one.
set -uo pipefail
DRY=0; [[ ${1:-} == --dry-run ]] && DRY=1
STALE_DAYS=${CHARTIZER_STALE_DAYS:-3}
CAP_KB=$(( ${CHARTIZER_TARGET_CAP_GB:-4} * 1024 * 1024 ))
REPO=$(cd "$(dirname "$0")/.." && pwd -P)
log() { echo "$(date '+%F %T') $*"; }
run() { if ((DRY)); then log "would run: $*"; else "$@"; fi }

busy() {
  { pgrep -lx 'cargo|rustc|xcodebuild|swift-build|swift-frontend|MSBuild'
    pgrep -lf 'GradleWrapperMain|org.gradle.launcher.GradleMain'; } 2>/dev/null | awk '{print $2}' | sort -u | tr '\n' ' '
}
# On a day of back-to-back builds most runs would land on one, so wait for a gap (30 quiet seconds) before giving up.
deadline=$((SECONDS + ${CHARTIZER_WAIT_MIN:-90} * 60)); waited=0
while :; do
  b=$(busy)
  if [[ -z "$b" ]]; then sleep $((DRY ? 0 : 30)); b=$(busy); [[ -z "$b" ]] && break; fi
  if ((DRY || SECONDS >= deadline)); then log "a build is running, skipped: $b"; exit 0; fi
  ((waited)) || log "a build is running, waiting for it: $b"
  waited=1; sleep 20
done

checkouts() {
  if git -C "$REPO" rev-parse --git-dir >/dev/null 2>&1; then
    git -C "$REPO" worktree list --porcelain | sed -n 's/^worktree //p'
    # Clones a Claude thread made in its scratch folder. Only their build output goes, never their sources.
    for d in /private/tmp/claude-"$(id -u)"/s/*/scratchpad/*/; do [[ -f "$d/core/Cargo.toml" && -x "$d/clean.sh" ]] && echo "${d%/}"; done
  else
    for d in "$HOME"/*/; do [[ -f "$d/core/Cargo.toml" && -x "$d/clean.sh" ]] && echo "${d%/}"; done
  fi
}

while IFS= read -r co; do
  [[ -x "$co/clean.sh" && -f "$co/scripts/clean-lib.sh" ]] || continue
  outs=()
  for d in core/target apps/linux/target apps/apple/.build apps/apple/build apps/android/app/build apps/windows/Chartizer/bin dist; do
    [[ -d "$co/$d" ]] && outs+=("$co/$d")
  done
  ((${#outs[@]})) || continue
  if [[ -z "$(find "${outs[@]}" -maxdepth 2 -mtime -"$STALE_DAYS" -print -quit 2>/dev/null)" ]]; then
    log "$co: no build for $STALE_DAYS days, removing its build output"
    ((DRY)) || (cd "$co" && ./clean.sh all)
    continue
  fi
  kb=$(du -sk "$co/core/target" 2>/dev/null | awk '{print $1}')
  if (( ${kb:-0} > CAP_KB )); then
    log "$co: core/target is $((kb / 1048576)) GB, removing debug builds"
    ((DRY)) || (cd "$co" && source scripts/clean-lib.sh && \
      remove core/target/debug core/target/*/debug apps/linux/target/debug && clean_report "$co")
  fi
done < <(checkouts)

# Cargo target folders a thread put in its scratch folder with CARGO_TARGET_DIR (cargo marks them with CACHEDIR.TAG).
for t in /private/tmp/claude-"$(id -u)"/s/*/scratchpad/*/CACHEDIR.TAG; do
  [[ -f $t ]] || continue
  t=${t%/CACHEDIR.TAG}
  if [[ -z "$(find "$t" -maxdepth 2 -mtime -"$STALE_DAYS" -print -quit 2>/dev/null)" ]]; then log "removing $t"; run rm -rf "$t"
  elif (( $(du -sk "$t" 2>/dev/null | awk '{print $1}') > CAP_KB )); then
    for d in "$t"/debug "$t"/*/debug; do [[ -d $d ]] && { log "removing $d"; run rm -rf "$d"; }; done
  fi
done

if [[ $(uname) == Darwin ]]; then
  DD=~/Library/Developer/Xcode/DerivedData
  [[ -d $DD ]] && find "$DD" -mindepth 1 -maxdepth 1 -type d -mtime +3 | while IFS= read -r d; do log "removing $d"; run rm -rf "$d"; done
  if command -v xcrun >/dev/null; then
    run xcrun simctl delete unavailable
    run xcrun simctl runtime delete --notUsedSinceDays 30 2>/dev/null
    # Throwaway simulators a crashed ios-smoke / ios-ui-tests run left behind, and shut-down simulators that grew
    # past 2 GB and weren't used for 3 days (erased: back to a fresh device, the next run installs the app again).
    xcrun simctl list devices | sed -nE 's/^ +(.*) \(([0-9A-F-]{36})\) \(Shutdown\).*/\2 \1/p' | while read -r id name; do
      dir=~/Library/Developer/CoreSimulator/Devices/$id
      if [[ $name == chartizer-* ]]; then log "deleting simulator $name"; run xcrun simctl delete "$id"
      elif (( $(du -sk "$dir" 2>/dev/null | awk '{print $1}') > 2097152 )) && [[ -z $(find "$dir/data" -maxdepth 1 -mtime -3 -print -quit 2>/dev/null) ]]; then
        log "erasing simulator $name ($(du -sh "$dir" | awk '{print $1}'))"; run xcrun simctl erase "$id"
      fi
    done
  fi
  command -v brew >/dev/null && run brew cleanup --prune=7 -q
  if ! pgrep -f 'qemu-system-aarch64.*-avd' >/dev/null; then
    for s in ~/.android/avd/*.avd/snapshots; do [[ -d $s ]] && { log "removing $s"; run rm -rf "$s"; }; done
  fi
fi
log "free space: $(df -h "$HOME" | awk 'NR==2 {print $4}')"
