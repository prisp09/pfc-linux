#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds dist/pfc-linux_<version>_<arch>.deb (Debian, Ubuntu, Zorin, Mint, Pop!_OS...)
#   packaging/deb/build-deb.sh
# Builds with cargo first unless BIN=path/to/pfc-linux points at a ready-made program.
# DEB_MAINTAINER overrides the maintainer field.
set -euo pipefail
cd "$(dirname "$0")/../.."
VERSION="$(make -s version)"
ARCH="$(dpkg --print-architecture)"
MAINTAINER="${DEB_MAINTAINER:-Priyanshu Patel <97778509+prisp09@users.noreply.github.com>}"
BIN="${BIN:-target/release/pfc-linux}"
ROOT="build/deb"
[ -x "$BIN" ] || make -s build
rm -rf "$ROOT" && mkdir -p "$ROOT/DEBIAN" dist

make -s DESTDIR="$ROOT" PREFIX=/usr BIN="$BIN" install
cat > "$ROOT/usr/share/doc/pfc-linux/copyright" <<'COPYRIGHT'
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: pfc-linux
Source: https://github.com/prisp09/pfc-linux

Files: *
Copyright: 2026 Priyanshu Patel
License: GPL-3.0-or-later
 This program is free software: you can redistribute it and/or modify it under
 the terms of the GNU General Public License as published by the Free Software
 Foundation, either version 3 of the License, or (at your option) any later
 version.
 .
 This program is distributed in the hope that it will be useful, but WITHOUT ANY
 WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A
 PARTICULAR PURPOSE. See the GNU General Public License for more details.
 .
 On Debian systems, the complete text of the GNU General Public License version
 3 can be found in /usr/share/common-licenses/GPL-3.
COPYRIGHT

# The window loads its graphics libraries (OpenGL/EGL, Wayland, X11, xkbcommon) when it opens,
# so they are listed here by hand.
cat > "$ROOT/DEBIAN/control" <<CONTROL
Package: pfc-linux
Version: $VERSION
Section: utils
Priority: optional
Architecture: $ARCH
Depends: libc6 (>= 2.35), libgcc-s1, libegl1, libgl1, libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrender1, libxkbcommon0, libxkbcommon-x11-0
Recommends: xdg-utils, libnotify-bin, xdg-desktop-portal
Suggests: claude-desktop
Installed-Size: $(du -sk "$ROOT/usr" | cut -f1)
Maintainer: $MAINTAINER
Homepage: https://github.com/prisp09/pfc-linux
Description: Profiles for Claude: run separate Claude accounts in Claude Code, Claude Desktop and VS Code
 A small desktop app for keeping several Claude accounts (for example personal
 and work) signed in at once. Each profile gets its own Claude Code settings
 folder, its own Claude Desktop window, its own VS Code window or account
 switch, plus optional terminal commands such as claude-work and app-menu
 entries. Not affiliated with Anthropic.
CONTROL

for script in postinst postrm; do
  cat > "$ROOT/DEBIAN/$script" <<'SCRIPT'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t /usr/share/icons/hicolor || true
exit 0
SCRIPT
  chmod 755 "$ROOT/DEBIAN/$script"
done

dpkg-deb --root-owner-group --build "$ROOT" "dist/pfc-linux_${VERSION}_${ARCH}.deb" >/dev/null
rm -rf build
echo "dist/pfc-linux_${VERSION}_${ARCH}.deb"
