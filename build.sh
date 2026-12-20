#!/bin/bash
# Builds one of the apps: each app's own script (apps/<app>/build.sh) does the work with its platform's usual tools,
# the same commands CI runs (.github/workflows), and says what is missing when this machine can't build it.
#   ./build.sh mac [--install]   the Mac app → dist/Chartizer.app (apps/apple/build.sh). --install builds in a temporary
#                                folder and installs /Applications/Chartizer.app (refused while it runs), no copy left
#                                in the project: the way to update the Mac app.
#   ./build.sh ios [sim]         the iPhone / iPad app → dist/Chartizer-iOS.ipa, unsigned; sim: dist/Chartizer-iOS-sim.app
#                                (apps/apple/build-ios.sh)
#   ./build.sh linux [--check|--install]   the Linux app → apps/linux/target/release/chartizer (apps/linux/build.sh)
#   ./build.sh windows           the Windows app, on Windows (Git Bash) → apps/windows/Chartizer/bin/… (apps/windows/build.sh)
#   ./build.sh android           the Android app → apps/android/app/build/outputs/apk/debug/app-debug.apk (apps/android/build.sh)
# CHARTIZER_DIST=<dir> puts the mac and ios builds in <dir> instead of dist (a test build in a scratch folder).
# ./clean.sh removes build output the same way.
set -euo pipefail
cd "$(dirname "$0")"
usage() {
  sed -n '4,12p' "$0" | sed 's/^# \{0,1\}//' >&2
}
app=${1:-}
case $app in
  mac) shift; exec apps/apple/build.sh "$@" ;;
  ios) shift; exec apps/apple/build-ios.sh "$@" ;;
  linux|windows|android) shift; exec "apps/$app/build.sh" "$@" ;;
  -h|--help) usage; exit 0 ;;
  "") echo "usage: ./build.sh mac|ios|linux|windows|android [options]" >&2; usage; exit 2 ;;
  --install) echo "error: ./build.sh needs the app first: ./build.sh mac --install" >&2; exit 2 ;;
  *) echo "error: unknown app '$app'" >&2; echo "usage: ./build.sh mac|ios|linux|windows|android [options]" >&2; usage; exit 2 ;;
esac
