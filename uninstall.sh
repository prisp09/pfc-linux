#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# PFC - uninstaller for the per-user install (install.sh).
# Removes the app, its menu entries and the profile terminal commands it created.
# Never deletes your Claude sign-ins or data folders.
set -uo pipefail

APP_ID="pfc-linux"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
CONF="${XDG_CONFIG_HOME:-$HOME/.config}/$APP_ID"
BIN="$HOME/.local/bin"

echo "Uninstalling PFC"

# Undo shortcuts and sign-in link routing (uses the app itself, if it's still there)
if [ -x "$BIN/$APP_ID" ]; then
  "$BIN/$APP_ID" --remove-shortcuts || true
elif command -v "$APP_ID" >/dev/null 2>&1; then
  "$APP_ID" --remove-shortcuts || true
fi

rm -f "$DATA/applications/$APP_ID.desktop"
for n in 16 24 32 48 64 128 256 512; do rm -f "$DATA/icons/hicolor/${n}x$n/apps/$APP_ID.png"; done
rm -f "$DATA/icons/hicolor/scalable/apps/$APP_ID.svg"
if command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -f "$DATA/icons/hicolor/icon-theme.cache" ]; then
  gtk-update-icon-cache -q -t -f "$DATA/icons/hicolor" >/dev/null 2>&1 || true
fi
# only remove the program if it really is PFC
if [ -f "$BIN/$APP_ID" ] && "$BIN/$APP_ID" --version 2>/dev/null | grep -q '^PFC '; then
  rm -f "$BIN/$APP_ID"
fi
if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true; fi

if [ -d "$CONF" ]; then
  read -r -p "Also forget your profile list ($CONF)? Sign-ins are kept either way. [y/N] " ans || ans=""
  [[ "$ans" =~ ^[Yy] ]] && rm -rf "$CONF" && echo "  Profile list removed."
fi

echo
echo "Done. Your Claude sign-ins are still in their folders, for example:"
find "$HOME" "${XDG_CONFIG_HOME:-$HOME/.config}" -maxdepth 1 \( -name '.claude' -o -name '.claude-*' -o -name 'Claude*' \) \
  -not -name '*.json' 2>/dev/null | sed 's/^/  /' || true
