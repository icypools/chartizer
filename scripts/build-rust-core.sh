#!/bin/bash
# Builds the Rust core's C ABI (core/chartizer-ffi) as a static library for the Mac and iOS apps: one fat library per
# platform in apps/apple/build/rust/lib/<macos|ios|ios-simulator>, packaged as apps/apple/build/rust/ChartizerFFI.xcframework
# (gitignored; inside the Swift package, which SwiftPM requires of a binary target)
# with the hand-written header in core/chartizer-ffi/include. ./build.sh mac (apps/apple/build.sh), ./build.sh ios
# (apps/apple/build-ios.sh) and the Xcode project (apps/apple/ios/project.yml) run it before they compile; a slice whose
# sources haven't changed isn't rebuilt.
#   scripts/build-rust-core.sh                 every slice: macOS (arm64 + x86_64), iOS device (arm64), simulator (arm64 + x86_64)
#   scripts/build-rust-core.sh macos           the macOS slice only
#   scripts/build-rust-core.sh ios             the two iOS slices;   ios-device / ios-simulator   one of them
# Needs rustup (https://rustup.rs) with the Apple targets:
#   rustup target add aarch64-apple-darwin x86_64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
# Cargo's output goes to core/target (or $CARGO_TARGET_DIR).
# CHARTIZER_RUST_TARGETS="<triple> …" builds only those of a slice's targets (CI: a job on an arm64 runner that runs
# the app there needs no x86_64 code); a slice left with none of its targets is an error.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
WHAT=${1:-all}

# Run in a clean environment: Xcode's build settings (SDKROOT, *_DEPLOYMENT_TARGET, …) would otherwise reach cargo and
# break its host builds (build scripts, proc macros). rustup's usual place goes first on PATH (Xcode's PATH lacks it).
if [ -z "${CHARTIZER_RUST_ENV:-}" ]; then
  keep=(HOME="$HOME" PATH="$HOME/.cargo/bin:$PATH" TMPDIR="${TMPDIR:-/tmp}" CHARTIZER_RUST_ENV=1)
  for v in USER LANG DEVELOPER_DIR CARGO_HOME RUSTUP_HOME RUSTUP_TOOLCHAIN CARGO_TARGET_DIR CHARTIZER_RUST_TARGETS; do
    [ -n "${!v:-}" ] && keep+=("$v=${!v}")
  done
  exec env -i "${keep[@]}" "$ROOT/scripts/build-rust-core.sh" "$@"
fi

OUT=apps/apple/build/rust
INC=core/chartizer-ffi/include
TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/core/target}

case $WHAT in
  macos) slices=(macos) ;;
  ios) slices=(ios ios-simulator) ;;
  ios-device) slices=(ios) ;;
  ios-simulator) slices=(ios-simulator) ;;
  all) slices=(macos ios ios-simulator) ;;
  *) echo "usage: $0 [all|macos|ios|ios-device|ios-simulator]" >&2; exit 2 ;;
esac
targets_of() {
  local all t out=()
  case $1 in
    macos) all="aarch64-apple-darwin x86_64-apple-darwin" ;;
    ios) all="aarch64-apple-ios" ;;
    ios-simulator) all="aarch64-apple-ios-sim x86_64-apple-ios" ;;
  esac
  [ -z "${CHARTIZER_RUST_TARGETS:-}" ] && { echo $all; return; }
  for t in $all; do [[ " $CHARTIZER_RUST_TARGETS " == *" $t "* ]] && out+=("$t"); done
  [ ${#out[@]} -gt 0 ] || { echo "error: CHARTIZER_RUST_TARGETS ($CHARTIZER_RUST_TARGETS) has none of the $1 slice's targets ($all)" >&2; exit 1; }
  echo "${out[@]}"
}
for name in "${slices[@]}"; do targets_of "$name" >/dev/null; done

# The header is hand-written (no cbindgen needed): every exported function must be declared in it.
missing=0
for f in $(grep -ho 'pub extern "C" fn [a-z_0-9]*' core/chartizer-ffi/src/*.rs | awk '{print $5}'); do
  grep -q "[ *]$f(" "$INC/chartizer_ffi.h" || { echo "error: $INC/chartizer_ffi.h: $f is missing" >&2; missing=1; }
done
[ $missing = 0 ] || exit 1

# Only the slices whose sources changed since they were built.
inputs=(core/Cargo.toml core/Cargo.lock core/chartizer-core core/chartizer-data core/chartizer-ffi scripts/build-rust-core.sh)
stale=()
for name in "${slices[@]}"; do
  lib=$OUT/lib/$name/libchartizer_ffi.a
  if [ ! -f "$lib" ] || [ -n "$(find "${inputs[@]}" -newer "$lib" -type f \( -name '*.rs' -o -name '*.toml' -o -name '*.lock' -o -name '*.h' -o -name '*.sh' \) -print -quit)" ]; then
    stale+=("$name")
  fi
done
if [ ${#stale[@]} = 0 ] && [ -f "$OUT/ChartizerFFI.xcframework/Info.plist" ]; then
  exit 0
fi

if [ ${#stale[@]} -gt 0 ]; then
  need=()
  for name in "${stale[@]}"; do need+=($(targets_of "$name")); done
  if ! command -v cargo >/dev/null 2>&1 || ! command -v rustup >/dev/null 2>&1; then
    echo "error: the Rust core needs rustup (https://rustup.rs), then: rustup target add ${need[*]}" >&2
    echo "error: (the app can't be built without it: there is no Swift-only build any more)" >&2
    exit 1
  fi
  installed=$(rustup target list --installed 2>/dev/null || true)
  absent=()
  for t in "${need[@]}"; do grep -qx "$t" <<<"$installed" || absent+=("$t"); done
  if [ ${#absent[@]} -gt 0 ]; then
    echo "error: the Rust core needs these targets: rustup target add ${absent[*]}" >&2
    echo "error: (the app can't be built without it: there is no Swift-only build any more)" >&2
    exit 1
  fi
fi

build() {   # target → its static library's path
  local t=$1
  # The apps' deployment targets, for the C and assembly parts of dependencies (cc) as well as rustc. Not
  # MACOSX_DEPLOYMENT_TARGET: cargo would apply it to the host's proc macros too, which dyld then refuses to load.
  case $t in
    *-apple-ios*) export IPHONEOS_DEPLOYMENT_TARGET=17.0 ;;
    *-apple-darwin) export "CFLAGS_${t//-/_}=-mmacosx-version-min=14.0" ;;
  esac
  # No ureq: URLSession sends every request (cz_set_http, cz_broker_set_http).
  (cd core && cargo rustc -q -p chartizer-ffi --lib --release --no-default-features --target "$t" --crate-type staticlib) >&2 || exit 1   # (set -e is off inside $(build …))
  echo "$TARGET_DIR/$t/release/libchartizer_ffi.a"
}

for name in "${stale[@]}"; do
  libs=()
  for t in $(targets_of "$name"); do lib=$(build "$t"); libs+=("$lib"); done
  mkdir -p "$OUT/lib/$name"
  lipo -create "${libs[@]}" -output "$OUT/lib/$name/libchartizer_ffi.a.tmp"
  strip -S -x "$OUT/lib/$name/libchartizer_ffi.a.tmp" 2>/dev/null || true
  mv "$OUT/lib/$name/libchartizer_ffi.a.tmp" "$OUT/lib/$name/libchartizer_ffi.a"
done

# The xcframework holds every slice built so far (SwiftPM reads its macOS slice; the Xcode project links the iOS
# slices from apps/apple/build/rust/lib directly).
args=()
for name in macos ios ios-simulator; do
  if [ -f "$OUT/lib/$name/libchartizer_ffi.a" ]; then args+=(-library "$OUT/lib/$name/libchartizer_ffi.a" -headers "$INC"); fi
done
rm -rf "$OUT/ChartizerFFI.xcframework"
xcodebuild -create-xcframework "${args[@]}" -output "$OUT/ChartizerFFI.xcframework" >/dev/null
echo "Built $OUT/ChartizerFFI.xcframework ($(ls "$OUT/ChartizerFFI.xcframework" | grep -v Info.plist | tr '\n' ' '))"
