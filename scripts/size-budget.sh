#!/bin/bash
# The Mac app's size against its budget: the app bundle, its main binary (Swift shell + the Rust core, statically
# linked) and the MCP bridge. Sizes are deterministic, so CI runs it after building the app (.github/workflows/apple.yml);
# scripts/resource-check.sh runs it too. Raise a budget only on purpose, with the reason in the commit.
#   scripts/size-budget.sh <app>
# Budgets in KB (env, to override): SIZE_MAX_APP_KB, SIZE_MAX_BIN_KB, SIZE_MAX_MCP_KB.
set -euo pipefail
APP=${1:?app}
kb() { echo $(( ($(stat -f %z "$1") + 1023) / 1024 )); }
app=$(du -sk "$APP" | cut -f1)
bin=$(kb "$APP/Contents/MacOS/Chartizer")
mcp=$(kb "$APP/Contents/MacOS/chartizer-mcp")
fail=0
check() { # name value budget
  if (( $2 <= $3 )); then printf '  %-24s %6d KB (budget %d KB)\n' "$1" "$2" "$3"
  else printf '  %-24s %6d KB OVER budget %d KB\n' "$1" "$2" "$3"; fail=1; fi
}
check "app bundle" "$app" "${SIZE_MAX_APP_KB:-12800}"
check "main binary" "$bin" "${SIZE_MAX_BIN_KB:-11776}"
check "chartizer-mcp" "$mcp" "${SIZE_MAX_MCP_KB:-512}"
exit $fail
