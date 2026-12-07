# Changelog

## 2.0.1

- **Licensed under GPL-3.0-or-later.** Forks and changed versions that are shared must stay open source under the same license, and the license includes a patent grant from everyone who contributes.

## 2.0.0

- **New name: PFC - Linux** (Profiles For Claude). The program is now `pfc-linux`. An existing Claude Profiles setup moves over by itself the first time PFC starts: your profiles, commands and sign-ins are kept, and the old menu entries and icons are replaced.
- **Rewritten in Rust.** The app is now a single program with an [egui](https://github.com/emilk/egui) window. Python and Tk are no longer needed.
  - Your profiles carry over: the profile list (`~/.config/claude-profiles/profiles.json`) has the same format, and terminal commands and menu entries are rewritten the first time you change a profile.
  - Runs natively on Wayland as well as X11. Folder pickers use your desktop's own dialog.
  - The window follows your display's scale factor, and `Ctrl` `+` / `-` / `0` zoom it. `CLAUDE_PROFILES_SCALE` is gone.
  - Packages are now per architecture (`_amd64.deb`, `.x86_64.rpm`), and there's a ready-to-run tarball with `install.sh` for any other distro.
- New app icon: two profile cards side by side, installed in every common size.
- **Dark mode.** Settings → Appearance offers Light, Dark, or Match system. Light is the look you already know.
- Each profile gets Claude Desktop's own icon recolored to the profile's color, on its menu entry (and so in launchers and docks). The icon is made from the copy your Claude Desktop installed (none of Claude's artwork ships with this program) and is added to your icon theme, so every desktop finds it.
  - On X11 desktops the profile's open Claude Desktop windows get the colored icon too, in taskbars that show window icons (Xfce, MATE, LXQt, Openbox with tint2 and others).
  - On Wayland, and in taskbars that group windows by app (GNOME, KDE Plasma, Cinnamon), open Claude Desktop windows keep Claude's one icon: Claude Desktop gives every window the same app id, whatever profile it belongs to.
- **KDE Plasma (Wayland): each profile's Claude Desktop is its own app in the taskbar,** named "Claude (Work)" and so on, with the profile's colored icon. Each profile runs Claude Desktop from its own copy of the program file, and a window rule per profile maps those windows to the profile's menu entry. It can be turned off in Settings, and `--remove-shortcuts` removes the rules and copies. Other desktops have no way to regroup windows.
- The app window now has its icon on X11 (the 256 px picture was too big for X11 to accept, so the window had none) and a complete window class (`pfc-linux`), so docks, taskbars and window rules match it on every desktop.
- On KDE Plasma, menu entries name their icon by file path, so Plasma shows a new icon right away instead of a blank one until you log out and back in. Other desktops get icon names, which some (Xfce's panel) require.
- Claude Desktop windows are recognized when Electron rewrites its process title, so a profile's open window shows as open and can be closed. Claude Desktop's crash reporter and helper programs are no longer mistaken for your normal Claude window.
- Profile VS Code windows no longer stop with "Unable to write into user settings because the file has unsaved changes". The generated settings no longer set `extensions.autoUpdate` (newer VS Code rewrote it, leaving unsaved changes behind), the file is only rewritten when something changed and never while that window is open, and VS Code's leftover unsaved copy is cleared.
- Checkboxes are drawn as clear square boxes, and a terminal command's "Ready" mark is now a checkbox you can untick to remove the command.
- `--doctor` and `--list` no longer create a profile list when there isn't one yet.
- The test suite only stops processes it started. Before, running it could close a Claude Desktop window you had open.

## 1.2.2

- Polish from an independent design review: the items listed under 1.2.1 from "Buttons are sized to their labels" onward.

## 1.2.1

- **Responsive layout:** nothing gets cut off at any window size.
  - Every size follows your system's display scaling, not just the text.
  - Header buttons drop to a second line instead of disappearing.
  - Button rows and label/value rows wrap onto new lines as the window narrows.
  - Long names, emails, organizations, paths and hints wrap instead of being clipped.
  - The profile sidebar can be resized by dragging its edge, and the width is remembered.
  - The window has a minimum size based on what has to fit.
  - Buttons are sized to their labels and wrap as related groups. Actions that can't be used right now are hidden instead of greyed out.
  - Small buttons stay with their values. Wrapped status lines and emails line up, and emails break at "@".
  - Scrollbars, checkboxes, dropdowns and text fields use the app's colors and scale with the display.
  - Shorter hints, and filler text removed.
  - The manual Interface size setting is gone; the app follows your system's scaling (`CLAUDE_PROFILES_SCALE` still overrides it for troubleshooting).

## 1.2.0

- **Works across distributions.**
  - Packages for Debian/Ubuntu (.deb), Fedora/openSUSE (.rpm) and Arch (PKGBUILD), plus `make install` and a per-user `install.sh`.
  - VS Code detection reads the editor's own `product.json`, so Code - OSS (Arch), VSCodium, Insiders, Cursor, snap and Flatpak installs all find the right folders.
  - Terminal detection follows `$TERMINAL`, `xdg-terminal-exec`, the system default terminal on Debian, Ubuntu, Zorin and Mint (`x-terminal-emulator`, for example kitty), and your desktop's own terminal (KDE, GNOME, Xfce, MATE, LXQt, COSMIC and others). It supports 20+ terminals.
  - Follows `XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_CACHE_HOME`.
  - Recognizes community Claude Desktop builds (AUR, AppImage, Electron-wrapped).
  - If Tk is missing, a clear message shows the right package for your distro.
- **fish and nushell support:** **Copy env** uses your shell's syntax, and Claude Code installed only on your shell's PATH (for example `fish_add_path`) is found.
- `claude-profiles --doctor` prints what was detected, for bug reports.
- Sign-in status reads Claude Code's structured output and warns if Claude Code reports a different folder than the profile's.
- Automated tests on Arch, Fedora, openSUSE, Debian and Ubuntu.

## 1.1.0

- **VS Code support.** Each profile can switch your main VS Code's Claude account, or open its own VS Code window that shares your extensions and settings. Each profile also gets a `code-<name>` command and a menu action.

## 1.0.0

- First version: profiles for Claude Code and Claude Desktop, named terminal commands, app-menu entries, and sign-in link routing for Claude Desktop.
