#!/usr/bin/env bash
# Install a release build for the current user (or PREFIX for a custom prefix).
# This is a convenience installer, not a signed distribution package.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

prefix="${PREFIX:-$HOME/.local}"
if [[ -z "$prefix" || "$prefix" == "/" ]]; then
  echo "Refusing to install into '$prefix'. Set PREFIX explicitly." >&2
  exit 1
fi
if [[ "$prefix" != /* ]]; then
  prefix="$root/$prefix"
fi
if [[ "$prefix" == *" "* ]]; then
  echo "PREFIX with spaces is not supported by this launcher generator." >&2
  exit 1
fi

echo "Building circuitscope (release)…"
cargo build --release --locked -p circuitscope
binary="${CARGO_TARGET_DIR:-target}/release/circuitscope"
if [[ ! -f "$binary" ]]; then
  echo "Build output not found at $binary" >&2
  exit 1
fi

install -d "$prefix/bin" "$prefix/share/applications" \
  "$prefix/share/icons/hicolor/256x256/apps"
install -m 755 "$binary" "$prefix/bin/circuitscope"
# Use the absolute installed binary path. GNOME Shell's app launcher often
# does not have ~/.local/bin on its PATH, which would make a bare `Exec`/
# `TryExec` entry fail to show or launch.
desktop="$prefix/share/applications/navelect-circuitscope.desktop"
sed \
  -e "s|^Exec=.*|Exec=$prefix/bin/circuitscope %f|" \
  -e "s|^TryExec=.*|TryExec=$prefix/bin/circuitscope|" \
  packaging/navelect-circuitscope.desktop > "$desktop"
chmod 644 "$desktop"
install -m 644 crates/cs-app/assets/icon.png \
  "$prefix/share/icons/hicolor/256x256/apps/navelect-circuitscope.png"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$prefix/share/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" >/dev/null 2>&1 || true
fi

echo
echo "Installed:"
echo "  $prefix/bin/circuitscope"
echo "  $prefix/share/applications/navelect-circuitscope.desktop"
echo "  $prefix/share/icons/hicolor/256x256/apps/navelect-circuitscope.png"
echo
echo "Launch from the app menu, or run:"
echo "  $prefix/bin/circuitscope"
