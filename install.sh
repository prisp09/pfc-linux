#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# PFC - per-user installer. Works on any Linux distro; no root needed.
#   ./install.sh
# Run it from a release download (which has the pfc-linux program next to this
# script) or from a source checkout (it builds with cargo). Remove with ./uninstall.sh
set -euo pipefail

APP_ID="pfc-linux"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN="$HOME/.local/bin"
APPS="$DATA/applications"
ICONS="$DATA/icons/hicolor"

bold() { printf '\033[1m%s\033[0m\n' "$*"; }
note() { printf '  %s\n' "$*"; }

[ -f "$ROOT/data/$APP_ID.desktop" ] || { echo "Run this from the pfc-linux folder." >&2; exit 1; }
if [ "$(id -u)" = "0" ]; then
  echo "Run this as your normal user, not with sudo: it installs into your home folder." >&2
  echo "For a system-wide install use: make && sudo make install" >&2
  exit 1
fi

bold "Installing PFC"

# 1. Find or build the program
if [ -x "$ROOT/$APP_ID" ] && [ ! -d "$ROOT/$APP_ID" ]; then
  PROGRAM="$ROOT/$APP_ID"                       # release download
elif [ -f "$ROOT/Cargo.toml" ]; then
  CARGO="$(command -v cargo || true)"
  [ -n "$CARGO" ] || [ ! -x "$HOME/.cargo/bin/cargo" ] || CARGO="$HOME/.cargo/bin/cargo"
  if [ -z "$CARGO" ]; then
    echo
    note "Building from source needs Rust. Either:"
    note "  - download a release (it has the program ready to go), or"
    note "  - install Rust with your package manager (cargo) or from https://rustup.rs, then run this again."
    exit 1
  fi
  note "Building with $CARGO (the first build takes a few minutes)..."
  (cd "$ROOT" && "$CARGO" build --release --locked)
  PROGRAM="$ROOT/target/release/$APP_ID"
else
  echo "Couldn't find the $APP_ID program or its source code here." >&2
  exit 1
fi
"$PROGRAM" --version >/dev/null || { echo "$PROGRAM doesn't run on this computer." >&2; exit 1; }

# 2. Install it
mkdir -p "$BIN" "$APPS" "$ICONS/scalable/apps"
install -m 755 "$PROGRAM" "$BIN/$APP_ID.new" && mv -f "$BIN/$APP_ID.new" "$BIN/$APP_ID"
for n in 16 24 32 48 64 128 256 512; do
  mkdir -p "$ICONS/${n}x$n/apps"
  install -m 644 "$ROOT/data/icons/png/$n.png" "$ICONS/${n}x$n/apps/$APP_ID.png"
done
install -m 644 "$ROOT/data/icons/pfc-linux.svg" "$ICONS/scalable/apps/$APP_ID.svg"
# On KDE Plasma the menu entry names the icon file itself: Plasma reads the icon theme once at login
# and wouldn't find a newly installed icon by name until you log out. Every other desktop gets the
# icon name (Xfce's panel, for one, can't show an icon given as a file).
ICON_SED="s|^Icon=.*|Icon=$APP_ID|"
case ":${XDG_CURRENT_DESKTOP:-}:" in
  *:KDE:*) ICON_SED="s|^Icon=pfc-linux\$|Icon=$ICONS/scalable/apps/$APP_ID.svg|" ;;
esac
sed -e "s|^Exec=pfc-linux|Exec=$BIN/$APP_ID|" -e "$ICON_SED" "$ROOT/data/$APP_ID.desktop" > "$APPS/$APP_ID.desktop"
chmod 644 "$APPS/$APP_ID.desktop"
# Before it was renamed, the app was "Claude Profiles" (claude-profiles). Remove that install;
# the app moves your profiles over the first time it runs.
OLD="claude-profiles"
if [ -f "$DATA/$OLD/claude_profiles.py" ]; then rm -rf "${DATA:?}/${OLD:?}"; fi   # 1.x (Python) launcher folder
if [ -f "$BIN/$OLD" ] && { grep -q "$OLD:launcher" "$BIN/$OLD" 2>/dev/null \
     || "$BIN/$OLD" --version 2>/dev/null | grep -q '^Claude Profiles '; }; then
  rm -f "$BIN/$OLD"
  note "Removed the old Claude Profiles program (your profiles move over when PFC starts)."
fi
rm -f "$APPS/$OLD.desktop"
for n in 16 24 32 48 64 128 256 512; do rm -f "$ICONS/${n}x$n/apps/$OLD.png"; done
rm -f "$ICONS/scalable/apps/$OLD.svg"
if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database "$APPS" >/dev/null 2>&1 || true; fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then gtk-update-icon-cache -q -t "$ICONS" >/dev/null 2>&1 || true; fi

note "Program:  $BIN/$APP_ID ($("$BIN/$APP_ID" --version))"
note "Menu:     PFC - Linux"

# 3. Things worth knowing
missing=""
if command -v ldconfig >/dev/null 2>&1; then
  libs="$(ldconfig -p 2>/dev/null || true)"
  for lib in libEGL.so.1 libxkbcommon.so.0; do
    grep -q "$lib" <<<"$libs" || missing="$missing $lib"
  done
fi
if [ -n "$missing" ]; then
  echo
  note "The window needs these graphics libraries, which weren't found:$missing"
  if   command -v pacman  >/dev/null 2>&1; then note "  sudo pacman -S --needed libglvnd libxkbcommon libxkbcommon-x11"
  elif command -v apt-get >/dev/null 2>&1; then note "  sudo apt-get install libegl1 libgl1 libxkbcommon0 libxkbcommon-x11-0"
  elif command -v dnf     >/dev/null 2>&1; then note "  sudo dnf install mesa-libEGL libxkbcommon libxkbcommon-x11"
  elif command -v zypper  >/dev/null 2>&1; then note "  sudo zypper install libEGL1 libxkbcommon0 libxkbcommon-x11-0"
  fi
fi

case ":$PATH:" in
  *":$BIN:"*) ;;
  *) echo
     note "Note: $BIN isn't on your PATH yet. Most distros add it at login once it exists;"
     note "if profile commands like claude-work aren't found after logging back in, run:"
     case "$(basename "${SHELL:-sh}")" in
       fish) note "  fish_add_path ~/.local/bin" ;;
       nu)   note "  add ~/.local/bin to \$env.PATH in your nushell config" ;;
       *)    note "  echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.$(basename "${SHELL:-bash}")rc" ;;
     esac ;;
esac

echo
if command -v claude >/dev/null 2>&1 || [ -x "$HOME/.local/bin/claude" ]; then note "Claude Code: found"
else note "Claude Code: not installed yet (the app has an Install button)"; fi
if command -v claude-desktop >/dev/null 2>&1; then note "Claude Desktop: found"
else note "Claude Desktop: not found (optional)"; fi
command -v xdg-mime >/dev/null 2>&1 || note "Tip: install xdg-utils so Claude Desktop sign-ins reach the right profile."

echo
bold "Done. Open \"PFC - Linux\" from your app menu, or run: $APP_ID"
