#!/bin/bash
# Builds the Windows app (WinUI 3, C# over the Rust core's C ABI) the way CI does (.github/workflows/windows.yml):
#   cargo build --release -p chartizer-ffi -p chartizer-mcp in core → core/target/release/chartizer_ffi.dll and
#                                                                     chartizer-mcp.exe
#   msbuild Chartizer.csproj -restore (Release, x64, win-x64; ARM64, win-arm64 with CHARTIZER_WINDOWS_PLATFORM=ARM64,
#   as in the local ARM64 VM: docs/vms.md) in apps/windows/Chartizer
#                                                                   → apps/windows/Chartizer/bin/app (Chartizer.exe and all it needs, trimmed)
# The project picks the DLL up from core/target/release, so CARGO_TARGET_DIR must stay unset here. Run it from Git Bash
# as ./build.sh windows from the repository root (or apps/windows/build.sh directly).
# Needs Windows with Rust's MSVC toolchain (rustup, x86_64-pc-windows-msvc), the .NET SDK (dotnet) and MSBuild from
# Visual Studio 2022 or its Build Tools (.NET desktop development and Windows App SDK C# templates workloads).
set -euo pipefail
cd "$(dirname "$0")/../.."
[[ $# == 0 ]] || { echo "usage: ./build.sh windows" >&2; exit 2; }
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) ;;
  *) echo "error: the Windows build needs Windows (Git Bash) with dotnet, MSBuild (Visual Studio 2022 or its Build" >&2
     echo "error: Tools) and Rust's MSVC target (x86_64-pc-windows-msvc): run it on Windows." >&2
     exit 1 ;;
esac
if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
  echo "error: unset CARGO_TARGET_DIR: Chartizer.csproj takes chartizer_ffi.dll from core/target/release." >&2
  exit 1
fi
MSBUILD=$(command -v msbuild || command -v MSBuild.exe || true)
if [[ -z "$MSBUILD" ]]; then
  # Not on PATH outside a Developer prompt: ask the Visual Studio installer where it is.
  VSWHERE="${PROGRAMFILES:-C:/Program Files} (x86)/Microsoft Visual Studio/Installer/vswhere.exe"
  [[ -x "$VSWHERE" ]] || VSWHERE="C:/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe"
  if [[ -x "$VSWHERE" ]]; then
    MSBUILD=$("$VSWHERE" -latest -products '*' -requires Microsoft.Component.MSBuild -find 'MSBuild\**\Bin\MSBuild.exe' | head -1 | tr -d '\r')
  fi
fi
missing=()
if ! command -v cargo >/dev/null 2>&1; then
  missing+=("Rust (rustup, https://rustup.rs) with the MSVC toolchain")
elif [[ "$(rustc -vV | sed -n 's/^host: //p')" != *-pc-windows-msvc ]]; then
  missing+=("Rust's MSVC toolchain as the default (rustup default stable-x86_64-pc-windows-msvc)")
fi
command -v dotnet >/dev/null 2>&1 || missing+=("the .NET SDK (dotnet)")
[[ -n "$MSBUILD" ]] || missing+=("MSBuild (Visual Studio 2022 or its Build Tools; or run from a Developer prompt)")
if [[ ${#missing[@]} -gt 0 ]]; then
  echo "error: the Windows build needs:" >&2
  printf 'error:   %s\n' "${missing[@]}" >&2
  exit 1
fi
PLATFORM=${CHARTIZER_WINDOWS_PLATFORM:-x64}
case $PLATFORM in
  x64) RID=win-x64; TRIPLE=x86_64-pc-windows-msvc ;;
  ARM64) RID=win-arm64; TRIPLE=aarch64-pc-windows-msvc ;;
  *) echo "error: CHARTIZER_WINDOWS_PLATFORM is x64 or ARM64" >&2; exit 2 ;;
esac
# The DLL has to match the app's platform: built for the host, which must be that platform.
[[ "$(rustc -vV | sed -n 's/^host: //p')" == "$TRIPLE" ]] || { echo "error: $PLATFORM needs Rust's $TRIPLE toolchain as the default" >&2; exit 1; }
(cd core && cargo build --release -p chartizer-ffi -p chartizer-mcp)
# -switches, not /switches: Git Bash would take /p:… for a path and rewrite it.
rm -rf apps/windows/Chartizer/bin/app
# The list of the app's libraries, which MSBuild keeps from the last build even when the code uses another one: the app would
# not start.
[[ ! -d apps/windows/Chartizer/obj ]] || find apps/windows/Chartizer/obj -name '*.deps.json' -delete
(cd apps/windows/Chartizer && "$MSBUILD" Chartizer.csproj -restore -p:Configuration=Release -p:Platform=$PLATFORM \
  -p:RuntimeIdentifier=$RID -t:Publish -p:PublishDir=bin/app/ -v:minimal)
EXE=apps/windows/Chartizer/bin/app/Chartizer.exe
[[ -f "$EXE" ]] || { echo "error: $EXE wasn't built" >&2; exit 1; }
echo "Built $EXE (the MCP bridge: core/target/release/chartizer-mcp.exe)"
