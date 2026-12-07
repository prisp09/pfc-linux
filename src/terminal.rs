// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! Opening Claude Code, a shell, or sign-in in the user's terminal app.

use crate::claude::{Shell, find_cli, shell_exports};
use crate::config::{Profile, Settings};
use crate::paths::{self, which};
use crate::process;
use crate::quote;
use std::path::Path;

/// (name, argv prefix). The command we run is always a single executable script path, so
/// terminals that take "-e <string>" and ones that take "-e <argv...>" both work.
pub const TERMINALS: &[(&str, &[&str])] = &[
    ("xdg-terminal-exec", &["xdg-terminal-exec"]),
    ("x-terminal-emulator", &["x-terminal-emulator", "-e"]),
    ("ptyxis", &["ptyxis", "--new-window", "-x"]),
    ("kgx", &["kgx", "-e"]),
    ("gnome-terminal", &["gnome-terminal", "--"]),
    ("konsole", &["konsole", "-e"]),
    ("xfce4-terminal", &["xfce4-terminal", "-x"]),
    ("mate-terminal", &["mate-terminal", "-x"]),
    ("qterminal", &["qterminal", "-e"]),
    ("lxterminal", &["lxterminal", "-e"]),
    ("cosmic-term", &["cosmic-term", "-e"]),
    ("deepin-terminal", &["deepin-terminal", "-e"]),
    ("tilix", &["tilix", "-e"]),
    ("terminator", &["terminator", "-x"]),
    ("kitty", &["kitty"]),
    ("alacritty", &["alacritty", "-e"]),
    ("wezterm", &["wezterm", "start", "--"]),
    ("ghostty", &["ghostty", "-e"]),
    ("foot", &["foot"]),
    ("rio", &["rio", "-e"]),
    ("terminology", &["terminology", "-e"]),
    ("urxvt", &["urxvt", "-e"]),
    ("st", &["st", "-e"]),
    ("xterm", &["xterm", "-e"]),
];

/// Desktop environment -> the terminal it ships with (checked before the generic list).
const DESKTOP_TERMINALS: &[(&str, &[&str])] = &[
    ("kde", &["konsole"]),
    ("gnome", &["ptyxis", "kgx", "gnome-terminal"]),
    ("zorin", &["gnome-terminal", "ptyxis"]),
    ("ubuntu", &["ptyxis", "gnome-terminal"]),
    ("unity", &["gnome-terminal"]),
    ("pop", &["gnome-terminal", "cosmic-term"]),
    ("cosmic", &["cosmic-term"]),
    ("xfce", &["xfce4-terminal"]),
    ("mate", &["mate-terminal"]),
    ("lxqt", &["qterminal"]),
    ("lxde", &["lxterminal"]),
    ("x-cinnamon", &["gnome-terminal"]),
    ("cinnamon", &["gnome-terminal"]),
    ("budgie", &["tilix", "gnome-terminal"]),
    ("deepin", &["deepin-terminal"]),
];

#[derive(Debug, Clone, PartialEq)]
pub enum Terminal {
    Known {
        name: String,
        argv: Vec<String>,
    },
    /// A user template with {script} where the script path goes.
    Custom(String),
}

impl Terminal {
    pub fn name(&self) -> String {
        match self {
            Terminal::Known { name, .. } => name.clone(),
            Terminal::Custom(_) => "custom".into(),
        }
    }
    pub fn describe(&self) -> String {
        match self {
            Terminal::Known { argv, .. } => argv.join(" "),
            Terminal::Custom(t) => t.clone(),
        }
    }
}

fn known_argv(name: &str) -> Option<Vec<String>> {
    TERMINALS.iter().find(|(n, _)| *n == name).map(|(_, a)| a.iter().map(|s| s.to_string()).collect())
}

fn known(name: &str) -> Terminal {
    Terminal::Known { name: name.into(), argv: known_argv(name).unwrap_or_else(|| vec![name.into(), "-e".into()]) }
}

/// The terminal to run scripts in, or None.
pub fn detect_terminal(settings: &Settings) -> Option<Terminal> {
    let choice = settings.terminal.as_str();
    if choice == "custom" && !settings.terminal_custom.trim().is_empty() {
        return Some(Terminal::Custom(settings.terminal_custom.clone()));
    }
    if known_argv(choice).is_some() && which(choice).is_some() {
        return Some(known(choice));
    }
    if let Ok(env_term) = std::env::var("TERMINAL") {
        if let Some(parts) = quote::split(&env_term).filter(|p| !p.is_empty()) {
            if which(&parts[0]).is_some() {
                let base = Path::new(&parts[0]).file_name().unwrap().to_string_lossy().to_string();
                let argv = known_argv(&base).unwrap_or_else(|| {
                    let mut v = parts.clone();
                    v.push("-e".into());
                    v
                });
                return Some(Terminal::Known { name: base, argv });
            }
        }
    }
    if which("xdg-terminal-exec").is_some() {
        return Some(known("xdg-terminal-exec"));
    }
    // Debian/Ubuntu/Zorin/Mint: the system's chosen default terminal
    // (sudo update-alternatives --config x-terminal-emulator). Use it with its own syntax.
    if let Some(xte) = which("x-terminal-emulator") {
        if let Ok(real) = std::fs::canonicalize(&xte) {
            let target = real.file_name().unwrap().to_string_lossy().replace(".wrapper", "");
            if target != "x-terminal-emulator" && known_argv(&target).is_some() && which(&target).is_some() {
                return Some(known(&target));
            }
        }
    }
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    for de in desktops.split(':') {
        if let Some((_, names)) = DESKTOP_TERMINALS.iter().find(|(d, _)| *d == de) {
            for n in names.iter() {
                if which(n).is_some() {
                    return Some(known(n));
                }
            }
        }
    }
    TERMINALS.iter().find(|(n, _)| which(n).is_some()).map(|(n, _)| known(n))
}

pub fn available_terminals() -> Vec<String> {
    TERMINALS.iter().filter(|(n, _)| which(n).is_some()).map(|(n, _)| n.to_string()).collect()
}

/// Write `body` to a temporary bash script and open it in a terminal window.
pub fn run_in_terminal(settings: &Settings, body: &str, title: &str) -> Result<(), String> {
    let term = detect_terminal(settings).ok_or("No terminal app found. Pick one in Settings.")?;
    let dir = paths::cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let script = dir.join(format!("run-{}.sh", paths::random_hex()));
    let text =
        format!("#!/usr/bin/env bash\nrm -f -- \"$0\"\nprintf '\\033]0;%s\\007' {}\n{}\n", quote::sh(title), body);
    std::fs::write(&script, text).map_err(|e| e.to_string())?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    let s = script.display().to_string();
    let argv = match term {
        Terminal::Custom(tpl) => {
            let mut argv: Vec<String> = quote::split(&tpl)
                .ok_or("The custom terminal command has an unclosed quote.")?
                .into_iter()
                .map(|a| a.replace("{script}", &s))
                .collect();
            if !tpl.contains("{script}") {
                argv.push(s);
            }
            if argv.is_empty() {
                return Err("The custom terminal command is empty.".into());
            }
            argv
        }
        Terminal::Known { argv, .. } => {
            let mut a = argv;
            a.push(s);
            a
        }
    };
    paths::log(&format!("terminal: {}", argv.join(" ")));
    process::spawn_detached(&argv, None, None).map(|_| ()).map_err(|e| format!("Couldn't start {}: {e}", argv[0]))
}

fn banner(profile: &Profile) -> String {
    let where_ = if profile.cli_dir.is_empty() { paths::DEFAULT_CLI_DIR } else { &profile.cli_dir };
    format!(
        "printf '\\033[1m%s\\033[0m  %s\\n\\n' {} {}",
        quote::sh(&format!("Claude profile: {}", profile.name)),
        quote::sh(&format!("(Claude Code settings in {where_})"))
    )
}

fn cli_line(settings: &Settings) -> String {
    find_cli(settings).map(|c| quote::sh(&c)).unwrap_or_else(|| "claude".into())
}

fn exports(profile: &Profile, settings: &Settings) -> Vec<String> {
    shell_exports(profile, settings, Shell::Posix)
}

pub fn open_code(profile: &Profile, settings: &Settings, extra_args: &str) -> Result<(), String> {
    let workdir = profile.workdir_path().display().to_string();
    let mut lines = exports(profile, settings);
    lines.extend([
        banner(profile),
        format!("cd {} 2>/dev/null || cd ~", quote::sh(&workdir)),
        format!("{} {}", cli_line(settings), extra_args),
        "echo".into(),
        format!(
            "echo {}",
            quote::sh(&format!(
                "Claude Code exited. This shell still uses the {} profile - type claude to start again.",
                profile.name
            ))
        ),
        "exec \"${SHELL:-bash}\"".into(),
    ]);
    run_in_terminal(settings, &lines.join("\n"), &format!("Claude Code - {}", profile.name))
}

pub fn open_shell(profile: &Profile, settings: &Settings) -> Result<(), String> {
    let workdir = profile.workdir_path().display().to_string();
    let mut lines = exports(profile, settings);
    lines.extend([
        banner(profile),
        format!(
            "echo {}",
            quote::sh(&format!("Commands in this window use the {} profile. Try: claude", profile.name))
        ),
        format!("cd {} 2>/dev/null || cd ~", quote::sh(&workdir)),
        "exec \"${SHELL:-bash}\"".into(),
    ]);
    run_in_terminal(settings, &lines.join("\n"), &format!("Shell - {}", profile.name))
}

pub fn cli_signin(profile: &Profile, settings: &Settings) -> Result<(), String> {
    let cli = cli_line(settings);
    let mut lines = exports(profile, settings);
    lines.extend([
        banner(profile),
        "mkdir -p \"${CLAUDE_CONFIG_DIR:-$HOME/.claude}\"".into(),
        format!("echo {}", quote::sh(&format!("Signing in to Claude Code for the {} profile.", profile.name))),
        "echo 'A browser window will open. Sign in with the account you want for this profile.'".into(),
        "echo 'Tip: if the browser picks the wrong account, open the link in a private window.'".into(),
        "echo".into(),
        format!("{cli} auth login"),
        "echo".into(),
        format!("{cli} auth status --text"),
        "echo".into(),
        "read -r -p 'Done. Press Enter to close this window. ' _".into(),
    ]);
    run_in_terminal(settings, &lines.join("\n"), &format!("Sign in - {}", profile.name))
}

pub fn cli_signout(profile: &Profile, settings: &Settings) -> Result<(), String> {
    let mut lines = exports(profile, settings);
    lines.extend([
        banner(profile),
        format!("{} auth logout", cli_line(settings)),
        "echo".into(),
        "read -r -p 'Signed out. Press Enter to close this window. ' _".into(),
    ]);
    run_in_terminal(settings, &lines.join("\n"), &format!("Sign out - {}", profile.name))
}

pub fn install_cli(settings: &Settings) -> Result<(), String> {
    let body = [
        "echo 'Installing Claude Code with the official installer...'",
        "echo",
        paths::CLI_INSTALL_CMD,
        "echo",
        "read -r -p 'Finished. Press Enter to close, then click Refresh in PFC. ' _",
    ]
    .join("\n");
    run_in_terminal(settings, &body, "Install Claude Code")
}
