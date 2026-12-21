#!/bin/bash
# Builds the Mac app (the Swift package in apps/apple) into ./dist/Chartizer.app, or into $CHARTIZER_DIST/Chartizer.app
# when that is set (a scratch folder, so a test build doesn't replace an installed copy). Run it as ./build.sh mac
# from the repository root (or apps/apple/build.sh directly).
#   ./build.sh mac --install   builds in a temporary folder and moves the app to /Applications/Chartizer.app (replacing
#                              the one there; refused while it is running), leaving no copy in the project.
#                              CHARTIZER_INSTALL_DIR=<dir> installs into <dir> instead of /Applications (for testing
#                              the install itself in a scratch folder).
# Needs Xcode Command Line Tools (xcode-select --install) and, for the Rust core
# (required: the platform-neutral logic, core/), rustup with the macOS targets (scripts/build-rust-core.sh says
# which are missing).
set -euo pipefail
cd "$(dirname "$0")/../.."
PKG=apps/apple
BUILD=$PKG/.build
INSTALL=0
case "${1:-}" in
  --install) INSTALL=1 ;;
  "") ;;
  *) echo "usage: ./build.sh mac [--install]" >&2; exit 2 ;;
esac
if [[ "$(uname -s)" != Darwin ]] || ! command -v swift >/dev/null 2>&1 || ! command -v xcrun >/dev/null 2>&1; then
  echo "error: the Mac build needs macOS with Xcode or its Command Line Tools (swift, xcrun; xcode-select --install)" >&2
  echo "error: and rustup with the macOS targets: run it on a Mac." >&2
  exit 1
fi
INSTALL_DIR=${CHARTIZER_INSTALL_DIR:-/Applications}
if [[ $INSTALL == 1 && ! -d "$INSTALL_DIR" ]]; then
  echo "error: no folder $INSTALL_DIR to install into (CHARTIZER_INSTALL_DIR)" >&2
  exit 1
fi
DEST=$INSTALL_DIR/Chartizer.app
if [[ $INSTALL == 1 ]]; then
  if pgrep -qf "^$DEST/Contents/MacOS/Chartizer( |$)"; then
    echo "error: $DEST is running: quit Chartizer, then run ./build.sh mac --install again." >&2
    exit 1
  fi
  DIST=$(mktemp -d "${TMPDIR:-/tmp}/chartizer-install.XXXXXX")
  trap 'rm -rf "$DIST"' EXIT
else
  DIST=${CHARTIZER_DIST:-dist}
fi
if [[ "${CHARTIZER_RUST_CORE:-}" == "0" ]]; then
  echo "error: CHARTIZER_RUST_CORE=0 (the Swift-only app) is gone: the app needs the Rust core." >&2
  exit 1
fi
scripts/build-rust-core.sh macos
swift build -c release --arch arm64 --disable-index-store --package-path "$PKG" --scratch-path "$BUILD"
APP=$DIST/Chartizer.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$PKG/Resources/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"
cp "$BUILD/release/Chartizer" "$APP/Contents/MacOS/Chartizer"
strip -x "$APP/Contents/MacOS/Chartizer" || true
# SwiftPM records the deployment target as the SDK version too, which makes macOS run the app in its compatibility
# look (no Liquid Glass). Record the SDK it was really built with.
SDKV=$(xcrun --show-sdk-version)
vtool -set-build-version macos 14.0 "$SDKV" -replace -output "$APP/Contents/MacOS/Chartizer" "$APP/Contents/MacOS/Chartizer"
# The MCP bridge for AI agents is the Rust one (core/chartizer-mcp), the same as on Linux and Windows.
MCP_TARGET=${CARGO_TARGET_DIR:-$PWD/core/target}
env -u SDKROOT MACOSX_DEPLOYMENT_TARGET=14.0 PATH="$HOME/.cargo/bin:$PATH" \
  cargo build -q --release --manifest-path core/Cargo.toml -p chartizer-mcp --target aarch64-apple-darwin
cp "$MCP_TARGET/aarch64-apple-darwin/release/chartizer-mcp" "$APP/Contents/MacOS/chartizer-mcp"
strip -x "$APP/Contents/MacOS/chartizer-mcp" || true
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Chartizer</string>
  <key>CFBundleIdentifier</key><string>local.chartizer</string>
  <key>CFBundleExecutable</key><string>Chartizer</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force -s - "$APP"
du -sh "$APP"
if [[ $INSTALL == 1 ]]; then
  if pgrep -qf "^$DEST/Contents/MacOS/Chartizer( |$)"; then
    echo "error: Chartizer was opened during the build: quit it, then run ./build.sh mac --install again." >&2
    exit 1
  fi
  # The installed copy keeps one identity across builds when this Mac has a code-signing certificate
  # (CHARTIZER_SIGN_IDENTITY; by default an "Apple Development" one, whose Team ID lets the Keychain go on trusting
  # every build with the saved broker keys, else "Chartizer Local Signing", which macOS ties to each build's hash;
  # docs/build.md). Without one, or while macOS still waits for the first "Always Allow" on the certificate's key (no
  # limit from a terminal, where the person can answer it; 20 seconds otherwise, as when an agent runs it), the app
  # stays signed ad hoc.
  DEV=$(security find-identity -v -p codesigning 2>/dev/null | sed -n 's/.*"\(Apple Development: [^"]*\)".*/\1/p' | head -1)
  ID="${CHARTIZER_SIGN_IDENTITY:-${DEV:-Chartizer Local Signing}}"
  if security find-identity -p codesigning 2>/dev/null | grep -qF "\"$ID\""; then
    codesign --force -s "$ID" "$APP" 2>/dev/null & SIGN=$!
    if [[ -t 0 ]]; then WAIT=86400; else WAIT=20; fi
    ( sleep $WAIT; kill $SIGN 2>/dev/null ) & WATCH=$!
    if wait $SIGN 2>/dev/null; then
      echo "Signed as $ID"
    else
      codesign --force -s - "$APP"
      echo "note: not signed as $ID (allow codesign to use its key in the macOS prompt, with Always Allow); signed ad hoc"
    fi
    { kill $WATCH && wait $WATCH; } 2>/dev/null || true
  fi
  rm -rf "$DEST"
  ditto "$APP" "$DEST"
  echo "Installed $DEST"
else
  echo "Built $APP"
fi
