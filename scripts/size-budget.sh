#!/bin/bash
# An app's size against its budget, for every platform (a small app is a repo rule: CLAUDE.md). Sizes are deterministic:
# scripts/validate-local.sh checks each build, CI the Mac app, scripts/resource-check.sh too. Raise a budget only on
# purpose, with the reason in the commit; lower it when an app gets smaller.
#   scripts/size-budget.sh <Chartizer.app | Chartizer-iOS.ipa | app-release.apk | Linux binary | KB of the Windows folder>
# SIZE_BUDGET_KB overrides the budget (for the Mac app, the bundle's).
set -euo pipefail
APP=${1:?app}
kb() { echo $(( ($(wc -c < "$1") + 1023) / 1024 )); }
fail=0
check() { # name value budget
  if (( $2 <= $3 )); then printf '  %-24s %6d KB (budget %d KB)\n' "$1" "$2" "$3"
  else printf '  %-24s %6d KB OVER budget %d KB\n' "$1" "$2" "$3"; fail=1; fi
}
case $APP in
  *.app|*.app/)
    # The bundle, its main binary (Swift shell + the Rust core, statically linked) and the MCP bridge.
    check "Mac app" "$(du -sk "$APP" | cut -f1)" "${SIZE_BUDGET_KB:-12544}"
    check "main binary" "$(kb "$APP/Contents/MacOS/Chartizer")" 11520
    check "chartizer-mcp" "$(kb "$APP/Contents/MacOS/chartizer-mcp")" 512 ;;
  # As installed: the archive's files unpacked.
  *.ipa) check "iPhone app" "$(( $(unzip -l "$APP" | tail -1 | awk '{print $1}') / 1024 ))" "${SIZE_BUDGET_KB:-11392}" ;;
  *.apk) check "Android app (arm64)" "$(kb "$APP")" "${SIZE_BUDGET_KB:-14080}" ;;
  *[!0-9]*) check "Linux app" "$(kb "$APP")" "${SIZE_BUDGET_KB:-13824}" ;;
  *) check "Windows app (folder)" "$APP" "${SIZE_BUDGET_KB:-106496}" ;;
esac
exit $fail
