#!/bin/bash
# Builds the Linux app (GTK 4 / libadwaita over the Rust core) the way CI does (.github/workflows/linux.yml):
#   cargo build --release in apps/linux          → apps/linux/target/release/chartizer
#   cargo build --release -p chartizer-mcp in core → core/target/release/chartizer-mcp (the MCP bridge shipped beside it)
# ($CARGO_TARGET_DIR instead of each target folder when set). Run it as ./build.sh linux from the repository root (or
# apps/linux/build.sh directly).
#   ./build.sh linux           the build above (on Linux)
#   ./build.sh linux --check   cargo check of the app only (also on a Mac with Homebrew's gtk4 and libadwaita)
#   ./build.sh linux --install the build, then the app in your own account's launcher with its icon: the two binaries
#                              in ~/.local/bin, the desktop entry and the icon under ~/.local/share (PREFIX=<dir>
#                              instead of ~/.local); --uninstall removes those files again
# Needs Rust (rustup, https://rustup.rs), pkg-config and GTK 4 + libadwaita development files (Debian / Ubuntu:
# apt install libgtk-4-dev libadwaita-1-dev; Fedora: dnf install gtk4-devel libadwaita-devel).
set -euo pipefail
cd "$(dirname "$0")/../.."
CHECK=0
INSTALL=0
ID=io.github.chartizer.Chartizer
PREFIX="${PREFIX:-$HOME/.local}"
case "${1:-}" in
  --check) CHECK=1 ;;
  --install) INSTALL=1 ;;
  --uninstall)
    rm -f "$PREFIX/bin/chartizer" "$PREFIX/bin/chartizer-mcp" "$PREFIX/share/applications/$ID.desktop" \
      "$PREFIX"/share/icons/hicolor/{256x256,512x512}/apps/$ID.png
    echo "Removed Chartizer from $PREFIX"
    exit 0 ;;
  "") ;;
  *) echo "usage: ./build.sh linux [--check|--install|--uninstall]" >&2; exit 2 ;;
esac
if [[ $CHECK == 0 && "$(uname -s)" != Linux ]]; then
  echo "error: the Linux build needs Linux with Rust, GTK 4 and libadwaita (CI: ubuntu-24.04 with libgtk-4-dev and" >&2
  echo "error: libadwaita-1-dev): run it on Linux. Here, ./build.sh linux --check type-checks the app if gtk4 and" >&2
  echo "error: libadwaita are installed (brew install gtk4 libadwaita)." >&2
  exit 1
fi
missing=()
command -v cargo >/dev/null 2>&1 || missing+=("Rust (rustup, https://rustup.rs)")
if ! command -v pkg-config >/dev/null 2>&1; then
  missing+=("pkg-config")
else
  pkg-config --exists 'gtk4 >= 4.12' || missing+=("GTK 4.12+ development files (libgtk-4-dev / gtk4-devel / brew gtk4)")
  pkg-config --exists 'libadwaita-1 >= 1.5' || missing+=("libadwaita 1.5+ development files (libadwaita-1-dev / libadwaita-devel / brew libadwaita)")
fi
if [[ ${#missing[@]} -gt 0 ]]; then
  echo "error: the Linux build needs:" >&2
  printf 'error:   %s\n' "${missing[@]}" >&2
  exit 1
fi
if [[ $CHECK == 1 ]]; then
  (cd apps/linux && cargo check)
  echo "Checked apps/linux"
  exit 0
fi
(cd apps/linux && cargo build --release)
(cd core && cargo build --release -p chartizer-mcp)
echo "Built ${CARGO_TARGET_DIR:-apps/linux/target}/release/chartizer and ${CARGO_TARGET_DIR:-core/target}/release/chartizer-mcp"
if [[ $INSTALL == 1 ]]; then
  install -Dm755 "${CARGO_TARGET_DIR:-apps/linux/target}/release/chartizer" "$PREFIX/bin/chartizer"
  install -Dm755 "${CARGO_TARGET_DIR:-core/target}/release/chartizer-mcp" "$PREFIX/bin/chartizer-mcp"
  for size in 256 512; do
    install -Dm644 apps/shared/icon-$size.png "$PREFIX/share/icons/hicolor/${size}x${size}/apps/$ID.png"
  done
  # The launcher starts the installed binary by its path: ~/.local/bin is not on every session's PATH.
  mkdir -p "$PREFIX/share/applications"
  sed "s|^Exec=chartizer|Exec=$PREFIX/bin/chartizer|" apps/linux/data/$ID.desktop > "$PREFIX/share/applications/$ID.desktop"
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$PREFIX/share/applications" || true
  command -v gtk4-update-icon-cache >/dev/null 2>&1 && gtk4-update-icon-cache -q -t -f "$PREFIX/share/icons/hicolor" 2>/dev/null || true
  echo "Installed Chartizer in $PREFIX (the launcher shows it with its icon)"
fi
