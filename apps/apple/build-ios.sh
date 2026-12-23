#!/bin/bash
# Builds the iOS app (apps/apple/ios, XcodeGen) as an unsigned .ipa for sideloading: dist/Chartizer-iOS.ipa
# ($CHARTIZER_DIST instead of dist when set). Run it as ./build.sh ios from the repository root (or
# apps/apple/build-ios.sh directly).
# Needs Xcode (with the iOS platform) and XcodeGen (brew install xcodegen). Sign it when you install it
# (AltStore, SideStore, Sideloadly or Xcode; see README, "iPhone and iPad").
#   ./build.sh ios          device build → dist/Chartizer-iOS.ipa
#   ./build.sh ios sim      simulator build → dist/Chartizer-iOS-sim.app (xcrun simctl install booted …)
# The Rust core (required) is built by the project's "Rust core" build phase (scripts/build-rust-core.sh, needs
# rustup with the iOS targets).
set -euo pipefail
cd "$(dirname "$0")/../.."
case "${1:-}" in
  sim|"") ;;
  *) echo "usage: ./build.sh ios [sim]" >&2; exit 2 ;;
esac
missing=()
[[ "$(uname -s)" == Darwin ]] || missing+=("macOS")
command -v xcodebuild >/dev/null 2>&1 || missing+=("Xcode with the iOS platform (xcodebuild)")
command -v xcodegen >/dev/null 2>&1 || missing+=("XcodeGen (brew install xcodegen)")
if [[ ${#missing[@]} -gt 0 ]]; then
  echo "error: the iOS build needs $(IFS=,; echo "${missing[*]}" | sed 's/,/, /g'), and rustup with the iOS targets: run it on a Mac." >&2
  exit 1
fi
DD=$(mktemp -d /tmp/chartizer-ios.XXXXXX)          # DerivedData, deleted when done to keep the disk small
trap 'rm -rf "$DD"' EXIT
IOS=apps/apple/ios
DIST=${CHARTIZER_DIST:-dist}
(cd "$IOS" && xcodegen generate --quiet)
mkdir -p "$DIST"
DIST=$(cd "$DIST" && pwd)
if [[ "${1:-}" == "sim" ]]; then
  xcodebuild -quiet -project "$IOS/ChartizerMobile.xcodeproj" -scheme Chartizer -configuration Release \
    -destination 'generic/platform=iOS Simulator' -derivedDataPath "$DD" build
  rm -rf "$DIST/Chartizer-iOS-sim.app"
  cp -R "$DD/Build/Products/Release-iphonesimulator/Chartizer.app" "$DIST/Chartizer-iOS-sim.app"
  echo "Built $DIST/Chartizer-iOS-sim.app"
  exit 0
fi
xcodebuild -quiet -project "$IOS/ChartizerMobile.xcodeproj" -scheme Chartizer -configuration Release \
  -destination 'generic/platform=iOS' -derivedDataPath "$DD" \
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY="" build
STAGE="$DD/ipa"
mkdir -p "$STAGE/Payload"
cp -R "$DD/Build/Products/Release-iphoneos/Chartizer.app" "$STAGE/Payload/"
rm -f "$DIST/Chartizer-iOS.ipa"
(cd "$STAGE" && zip -qr -y "$DIST/Chartizer-iOS.ipa" Payload)
du -h "$DIST/Chartizer-iOS.ipa"
echo "Built $DIST/Chartizer-iOS.ipa (unsigned)"
