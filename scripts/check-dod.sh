#!/bin/sh
# Definition-of-done checks (see CLAUDE.md): no logic in the apps (scripts/check-app-logic.py), MCP tools documented in docs/mcp.md, the five-platform parity table.
cd "$(dirname "$0")/.." || exit 1
status=0
# The MCP tools are the core's registry (every platform serves it).
tools=$(grep -ho 'cmd("[a-z_]*"' core/chartizer-ffi/src/control.rs core/chartizer-ffi/src/control/*.rs | sed 's/.*"\(.*\)"/\1/' | sort -u)
missing=""
for t in $tools; do grep -q "\`$t\`" docs/mcp.md || missing="$missing $t"; done
if [ -n "$missing" ]; then echo "MCP tools not in docs/mcp.md:$missing"; status=1; fi
if [ -f docs/parity.md ]; then
  # The five-platform table (CLAUDE.md, "Five platforms"): Feature | Mac | iPhone | Linux | Windows | Android |
  # Verified | Notes. Each platform cell is ✓, open (a gap, listed under "Open items") or n/a (left out on purpose,
  # with the reason in the notes as "n/a: …").
  rows=$(sed -n '/^## Features/,/^## /p' docs/parity.md | grep '^| ' | grep -v '^| Feature ')
  [ -z "$rows" ] && { echo "docs/parity.md: no feature table under '## Features'"; status=1; }
  bad=$(echo "$rows" | awk -F'|' 'NF != 10 { print $2 }')
  [ -n "$bad" ] && { echo "docs/parity.md rows without the eight columns (Feature, Mac, iPhone, Linux, Windows, Android, Verified, Notes):"; echo "$bad" | sed 's/^ */  - /'; status=1; }
  cells=$(echo "$rows" | awk -F'|' 'NF == 10 { for (i = 3; i <= 7; i++) { c = $i; gsub(/^ +| +$/, "", c); if (c != "✓" && c != "open" && c != "n/a") { print $2 "(" c ")"; break } } }')
  [ -n "$cells" ] && { echo "docs/parity.md: cells must be ✓, open or n/a:"; echo "$cells" | sed 's/^ */  - /'; status=1; }
  noreason=$(echo "$rows" | awk -F'|' 'NF == 10 && ($3 $4 $5 $6 $7) ~ /n\/a/ && $9 !~ /n\/a: / { print $2 }')
  [ -n "$noreason" ] && { echo "docs/parity.md: n/a without a reason ('n/a: …' in the notes):"; echo "$noreason" | sed 's/^ */  - /'; status=1; }
  noitem=$(echo "$rows" | awk -F'|' 'NF == 10 && ($3 $4 $5 $6 $7) ~ /open/ && $9 !~ /Open: [0-9]/ { print $2 }')
  [ -n "$noitem" ] && { echo "docs/parity.md: open cells whose notes name no open item ('Open: <n>'):"; echo "$noitem" | sed 's/^ */  - /'; status=1; }
  items=$(sed -n '/^## Open items/,/^## /p' docs/parity.md | grep -o '^[0-9]*\.' | tr -d .)
  for n in $(echo "$rows" | grep -o 'Open: [0-9]*' | sed 's/Open: //' | sort -un); do
    echo "$items" | grep -qx "$n" || { echo "docs/parity.md: open item $n is referenced but not listed under '## Open items'"; status=1; }
  done
  gaps=$(echo "$rows" | grep -o '| open ' | wc -l | tr -d ' ')
  [ "$gaps" -gt 0 ] && echo "docs/parity.md: $gaps open platform gap(s) (see Open items)"
else
  echo "docs/parity.md is missing"; status=1
fi
# Indicators take their colors from the theme palette (Palette in Theme.swift), never literal colors.
lit=$(grep -n '"#[0-9A-Fa-f]\{6\}"' apps/apple/Sources/ChartizerCore/Indicators.swift)
if [ -n "$lit" ]; then echo "Literal colors in indicator code (use Palette):"; echo "$lit" | sed 's/^/  /'; status=1; fi
# No logic in the apps: it goes in the core.
python3 scripts/check-app-logic.py --test >/dev/null || { python3 scripts/check-app-logic.py --test; status=1; }
python3 scripts/check-app-logic.py || status=1
[ $status = 0 ] && echo "Definition of done: OK"
exit $status
