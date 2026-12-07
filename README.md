<p align="center">
  <img src="data/icons/pfc-linux.svg" width="96" alt="">
</p>

<h1 align="center">PFC - Linux</h1>

<p align="center"><b>Profiles For Claude - Linux</b><br>
Run several Claude accounts side by side on one Linux computer, without signing out.</p>

<p align="center">
  <a href="https://github.com/prisp09/pfc-linux/releases/latest"><img src="https://img.shields.io/github/v/release/prisp09/pfc-linux" alt="Latest release"></a>
  <a href="https://github.com/prisp09/pfc-linux/actions/workflows/ci.yml"><img src="https://github.com/prisp09/pfc-linux/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue" alt="GPL-3.0-or-later license"></a>
  <img src="https://img.shields.io/badge/made%20with-Rust-orange" alt="Made with Rust">
</p>

Keep a personal Pro account and a work Team account (or as many as you like) signed in at the same time, in all three places you use Claude:

- **Claude Code** in the terminal
- the **Claude Desktop** app
- the **Claude Code extension for VS Code** (also VSCodium, Code - OSS and Cursor)

Each profile gets its own commands (`claude-work`, `code-work`), its own Claude Desktop window and its own taskbar entry. No more logging out and back in.

<p align="center">
  <img src="docs/screenshots/profile.png" width="49%" alt="A Work profile signed in to Claude Code, with its own Claude Desktop and VS Code windows open">
  <img src="docs/screenshots/dark.png" width="49%" alt="The same view in dark mode">
</p>

### Highlights

- **One small native program.** Written in Rust with [egui](https://github.com/emilk/egui); runs on Wayland and X11, with no Python, Electron or runtime to install.
- **Every major distro.** Packages for Debian and Ubuntu (.deb), Fedora and openSUSE (.rpm) and Arch (PKGBUILD), plus a no-root `install.sh` for anything else. CI installs and runs it on Arch, Fedora, openSUSE, Debian and Ubuntu.
- **Safe by design.** Your existing Claude setup is never modified. Profiles only use documented settings, and the test suite runs against stand-in programs in a throwaway home folder.
- **Fits your desktop.** Light and dark mode, per-profile colors and icons, app-menu launchers, separate taskbar entries on KDE Plasma, and sign-in links that reach the right window.
- **Works with your shell.** bash, zsh, fish and nushell.

> **Unofficial.** PFC is an independent, community-made tool. It isn't affiliated with, endorsed by or sponsored by Anthropic. "Claude" is a trademark of Anthropic, used here only to say what the app works with. PFC changes nothing in your existing Claude setup: it only starts Claude with documented settings (Claude Code's `CLAUDE_CONFIG_DIR`, the VS Code extension's `claudeCode.environmentVariables`, and the standard `--user-data-dir` option of Claude Desktop and VS Code).

## What each profile gets

| | |
| --- | --- |
| **Claude Code** | Its own login, history and settings. You also get a terminal command you name yourself, like `claude-work`. |
| **Claude Desktop** | Its own window, with its own login and chats, running next to your normal one. |
| **VS Code** | Switch your main VS Code to the profile's account, or open a separate VS Code window that has your usual extensions and settings but the profile's account. You also get a command such as `code-work ~/project`. |
| **App menu** | Optional launchers such as **Claude (Work)** that you can pin to your dock or taskbar. |

Your normal Claude setup becomes the **Personal (default)** profile and stays exactly where it is.

<p align="center">
  <img src="docs/screenshots/new-profile.png" width="49%" alt="Creating a profile: name, folders and command names">
  <img src="docs/screenshots/vscode.png" width="49%" alt="VS Code options for a profile">
</p>

## Install

Download packages from the [latest release](https://github.com/prisp09/pfc-linux/releases/latest).

**Debian, Ubuntu, Linux Mint, Pop!_OS, Zorin OS, elementary**

```bash
sudo apt install ./pfc-linux_*_amd64.deb
```

**Fedora**

```bash
sudo dnf install ./pfc-linux-*.x86_64.rpm
```

**openSUSE**

```bash
sudo zypper install ./pfc-linux-*.x86_64.rpm
```

**Arch Linux, Manjaro, EndeavourOS, CachyOS** (build the package from this repository)

```bash
cd packaging/arch/pfc-linux && makepkg -si
```

**Any other distro, or without root**

Download `pfc-linux-<version>-x86_64-linux.tar.gz` from the release, then:

```bash
tar xf pfc-linux-*-x86_64-linux.tar.gz
cd pfc-linux-*-x86_64-linux
./install.sh          # installs into your home folder; ./uninstall.sh removes it
```

**From source** (needs [Rust](https://rustup.rs) 1.85 or newer)

```bash
git clone https://github.com/prisp09/pfc-linux.git
cd pfc-linux
./install.sh          # builds it, then installs into your home folder
```

To install system-wide from a checkout instead, run `make && sudo make install`.

### Requirements

- **A desktop session** (X11 or Wayland). The app is a single program; the only libraries it needs are the OpenGL, Wayland/X11 and keyboard libraries that every Linux desktop already has. The packages list them, and `install.sh` tells you if one is missing.
- **Claude Code.** If it's missing, the app has an **Install Claude Code** button that runs the official installer.
- **Claude Desktop (optional).** Anthropic ships an [official Linux beta](https://code.claude.com/docs/en/desktop-linux) for Debian and Ubuntu. Community packages for other distros, such as AppImage, AUR and RPM builds, also work if they provide a `claude-desktop` command. You can point the app at any other command in Settings.
- **VS Code (optional).** The app detects VS Code (.deb, .rpm, snap, Flatpak or AUR), Code - OSS, VS Code Insiders, VSCodium and Cursor.
- **`xdg-utils` (recommended).** Lets Claude Desktop sign-ins reach the right window.
- **`xdg-desktop-portal` (recommended).** Shows your desktop's own folder picker. Every major desktop includes it.

## Getting started

1. Open **PFC - Linux** and click **+ New profile**. Name it (for example "Work"); the folders and command names fill in for you, and you can change any of them.
2. **Claude Code → Sign in.** A terminal opens and your browser asks you to sign in. The page updates when you're done.
3. **Claude Desktop → Sign in...** A separate Claude window opens for this profile; sign in there.
4. **VS Code** (choose one or both):
   - **Switch my main VS Code to this**: your everyday VS Code now uses this account. Afterwards, reload its windows (`Ctrl+Shift+P` → *Developer: Reload Window*).
   - **Open VS Code window**: opens a separate VS Code with this account, running alongside your others.
5. Optional: **Add to app menu**, and pin **Claude (Work)** to your dock.

Then, from any terminal:

```bash
claude-work               # Claude Code, work account
code-work ~/my-project    # VS Code window, work account
claude                    # still your personal account
```

## How it works

- **Claude Code.** Each profile has its own config folder (for example `~/.claude-work`), selected with `CLAUDE_CONFIG_DIR`. The profile commands are small scripts in `~/.local/bin` that set the variable and run `claude`.
- **Claude Desktop.** Each profile starts the app with its own `--user-data-dir` (for example `~/.config/Claude-work`). Electron treats each data folder as a separate app instance, so the windows have separate logins.
- **Taskbar entries (KDE Plasma on Wayland).** Claude Desktop gives every window the same app id, so taskbars group all profiles under one "Claude". On Plasma, each profile instead runs Claude Desktop from its own copy of the program file (in `~/.local/share/pfc-linux/desktop`, refreshed when Claude Desktop updates), and a window rule (System Settings → Window Rules) shows those windows as "Claude (Work)" with the profile's colored icon. The copy is the same program, byte for byte. On btrfs and XFS it shares disk space with the original; elsewhere it takes about 225 MB per profile. Turn it off in Settings. Other desktops can't regroup windows, so there the profiles share one taskbar entry. On X11 desktops each window still gets its profile's icon.
- **Desktop sign-in links.** After you sign in, your browser returns to Claude through a `claude://` link, and Linux normally sends that link to your default Claude window. PFC registers itself for these links:
  - If you clicked **Sign in...** on a profile in the last 15 minutes, the link goes to that profile's window.
  - Otherwise it goes to your normal Claude, exactly as before.

  You can turn this off in Settings; uninstalling hands the links back to Claude.
- **VS Code, switching.** The app sets `claudeCode.environmentVariables` → `CLAUDE_CONFIG_DIR` in your VS Code `settings.json`. Comments and formatting are kept, and a backup is saved the first time.
- **VS Code, separate windows.** Each window is a second VS Code instance (`--user-data-dir`) that uses your normal extensions folder (`--extensions-dir`). It gets a copy of your settings each time it opens, with the profile's account filled in. Keybindings, snippets and tasks are linked to your main ones. The window title shows the profile name, and its built-in terminal runs `claude` as that profile.

### Where things live

| What | Where |
| --- | --- |
| Profile list and settings | `~/.config/pfc-linux/profiles.json` |
| Default Claude Code / Claude Desktop | `~/.claude`, `~/.config/Claude` (never modified) |
| A profile's Claude Code / Claude Desktop data | `~/.claude-<name>`, `~/.config/Claude-<name>` (you can change these) |
| A profile's separate VS Code instance | `~/.config/pfc-linux/vscode/<name>` |
| Commands / app-menu entries | `~/.local/bin/`, `~/.local/share/applications/pfc-linux-*.desktop` |
| Log | `~/.cache/pfc-linux/pfc-linux.log` (sign-in codes are never logged) |

All of these follow `XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_CACHE_HOME` if you've set them.

## Good to know

- **Running Claude Desktop more than once isn't officially supported by Anthropic.** It uses standard Electron behavior and works today, but a future Claude Desktop update could change that. Your normal Claude window is never affected.
- **Some Claude Desktop features may only work in one window at a time,** for example features that start a virtual machine.
- **Separate VS Code windows don't keep settings changes.** They take a fresh copy of your settings each time they open, so make changes in your main VS Code. They also don't update extensions themselves; your main VS Code does that for everyone.
- **Deleting a profile keeps its sign-in folders** unless you tick the box to remove them. The default folders are never deleted.

## Command line

```bash
pfc-linux                        # open the app
pfc-linux --list                 # list profiles and their commands
pfc-linux --open-code work       # Claude Code in a new terminal
pfc-linux --launch-desktop work  # Claude Desktop window
pfc-linux --open-vscode work .   # separate VS Code window
pfc-linux --vscode-switch work   # switch your main VS Code
pfc-linux --remove-shortcuts     # remove the commands and menu entries it created
pfc-linux --doctor               # what was detected (for bug reports)
```

## Troubleshooting

- **The window doesn't open:** run `pfc-linux` from a terminal to see the error. It works on both Wayland and X11; a missing graphics library is named in the message, and `install.sh` lists the package to install.
- **Dark mode:** pick **Settings → Appearance → Dark**, or **Match system** to follow your desktop's light or dark setting.
- **Text is too small or too big:** the app follows your display's scale factor (for example 125% or 200%). `Ctrl` `+` / `Ctrl` `-` zoom the window, and `Ctrl` `0` resets it.
- **The wrong terminal opens:** pick one under **Settings → Terminal app**, or set `$TERMINAL`. `xdg-terminal-exec` is used automatically if it's installed.
- **`claude-work: command not found`:** `~/.local/bin` isn't on your PATH. Log out and back in, or add it in your shell: `fish_add_path ~/.local/bin` (fish), or add `export PATH="$HOME/.local/bin:$PATH"` to `~/.bashrc` / `~/.zshrc`.
- **fish, zsh or nushell:** these all work. Terminals that the app opens start your own shell with the profile already set, and **Copy env** gives you commands in your shell's syntax (`set -gx` for fish, `$env.` for nushell). If Claude Code is only on your PATH through your shell config (for example `fish_add_path`), the app asks your shell where it is.
- **The browser signs in with the wrong account:** sign out on claude.ai in that browser, or open the sign-in link in a private window.
- **The VS Code extension still shows the old account:** reload the VS Code window after switching.

## Uninstall

- **Package installs:** run `pfc-linux --remove-shortcuts`, then remove the package (`apt remove`, `dnf remove`, `zypper remove` or `pacman -R pfc-linux`).
- **install.sh installs:** run `./uninstall.sh`.

Neither one deletes your Claude sign-ins.

## Contributing

Bug reports and pull requests are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md). The app is written in Rust with [egui](https://github.com/emilk/egui) for the window. `cargo test` runs the test suite against stand-in versions of `claude`, `claude-desktop` and `code` in a throwaway home folder, so you don't need real accounts and your own Claude setup is never touched.

## License

Copyright © 2026 [Priyanshu Patel](https://github.com/prisp09).

PFC - Linux is free software under the [GNU General Public License v3.0 or later](LICENSE). You can use it, study it, share it and change it. If you share a changed version (a fork, say), it must stay open source under the same license, with its source code available. The license also includes a patent grant: everyone who contributes code licenses any patents that code uses to every user, and loses their rights under the license if they sue over them.
