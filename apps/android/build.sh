#!/bin/bash
# Builds the Android app (Compose, Kotlin over the Rust core through JNA) the way CI does (.github/workflows/android.yml):
#   cargo ndk -t arm64-v8a -P 28 build --release -p chartizer-ffi in core
#                                         → apps/android/app/src/main/jniLibs/<abi>/libchartizer_ffi.so
#   gradle --no-daemon assembleRelease in apps/android
#                                         → apps/android/app/build/outputs/apk/release/app-release.apk (signed with this
#                                           machine's debug key)
# For 64-bit ARM, which every phone here runs; ANDROID_ABIS="x86_64" (or "arm64-v8a x86_64") builds for an Intel
# computer's emulator.
# Run it as ./build.sh android from the repository root (or apps/android/build.sh directly). Works on Linux, macOS or
# Windows (Git Bash) with:
#   Rust (rustup) with the Android targets: rustup target add aarch64-linux-android
#   cargo-ndk (cargo install cargo-ndk --locked) and the Android NDK ($ANDROID_NDK_HOME, or the newest under
#   $ANDROID_HOME/ndk)
#   the Android SDK ($ANDROID_HOME or $ANDROID_SDK_ROOT, or sdk.dir in apps/android/local.properties; Android Studio
#   installs it), JDK 17+ and Gradle 8.11 (CI's version; there is no Gradle wrapper in the repository).
set -euo pipefail
cd "$(dirname "$0")/../.."
[[ $# == 0 ]] || { echo "usage: ./build.sh android" >&2; exit 2; }
export ANDROID_ABIS=${ANDROID_ABIS:-arm64-v8a}
targets=()
abis=()
for a in $ANDROID_ABIS; do
  case $a in
    arm64-v8a) targets+=(aarch64-linux-android) ;;
    x86_64) targets+=(x86_64-linux-android) ;;
    *) echo "error: ANDROID_ABIS takes arm64-v8a and x86_64, not $a" >&2; exit 2 ;;
  esac
  abis+=(-t "$a")
done
SDK=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
if [[ -z "$SDK" && -f apps/android/local.properties ]]; then
  SDK=$(sed -n 's/^sdk\.dir=//p' apps/android/local.properties | head -1)
fi
if [[ -z "$SDK" ]]; then
  for d in "$HOME/Library/Android/sdk" "$HOME/Android/Sdk" "${LOCALAPPDATA:-}/Android/Sdk"; do
    [[ -d "$d" ]] && { SDK=$d; break; }
  done
fi
NDK=${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-${ANDROID_NDK_ROOT:-}}}
if [[ -z "$NDK" && -n "$SDK" && -d "$SDK/ndk" ]]; then
  NDK=$(ls -d "$SDK"/ndk/*/ 2>/dev/null | sort -V | tail -1)
  NDK=${NDK%/}
fi
missing=()
if ! command -v cargo >/dev/null 2>&1 || ! command -v rustup >/dev/null 2>&1; then
  missing+=("Rust (rustup, https://rustup.rs)")
else
  installed=$(rustup target list --installed 2>/dev/null || true)
  absent=()
  for t in "${targets[@]}"; do grep -qx "$t" <<<"$installed" || absent+=("$t"); done
  [[ ${#absent[@]} == 0 ]] || missing+=("the Android Rust targets: rustup target add ${absent[*]}")
  cargo ndk --version >/dev/null 2>&1 || missing+=("cargo-ndk: cargo install cargo-ndk --locked")
fi
[[ -n "$NDK" && -d "$NDK" ]] || missing+=("the Android NDK (set ANDROID_NDK_HOME, or install it with the SDK Manager)")
[[ -n "$SDK" && -d "$SDK" ]] || missing+=("the Android SDK (set ANDROID_HOME, or install Android Studio)")
java -version >/dev/null 2>&1 || missing+=("a JDK 17+ (java)")
command -v gradle >/dev/null 2>&1 || missing+=("Gradle 8.11 (gradle on PATH; there is no wrapper)")
if [[ ${#missing[@]} -gt 0 ]]; then
  echo "error: the Android build needs:" >&2
  printf 'error:   %s\n' "${missing[@]}" >&2
  exit 1
fi
export ANDROID_NDK_HOME=$NDK ANDROID_HOME=$SDK
rm -rf apps/android/app/src/main/jniLibs
# The library's relocations packed, which Android reads from 9 (the app's oldest) on: 1 MB less.
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,--pack-dyn-relocs=android+relr,--use-android-relr-tags"
(cd core && cargo ndk "${abis[@]}" -P 28 -o ../apps/android/app/src/main/jniLibs build --release -p chartizer-ffi)
# Without symbols (gradle strips only with an NDK of its own).
find apps/android/app/src/main/jniLibs -name '*.so' -exec "$NDK"/toolchains/llvm/prebuilt/*/bin/llvm-strip --strip-all {} +
find apps/android/app/src/main/jniLibs -name '*.so' -exec ls -la {} +
(cd apps/android && gradle --no-daemon assembleRelease)
echo "Built apps/android/app/build/outputs/apk/release/app-release.apk"
