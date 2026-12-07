// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! `pfc-linux --doctor`: a plain-text summary of what was detected, for bug reports.

use crate::claude::{find_cli, find_desktop};
use crate::config::Config;
use crate::desktop::xdg_default_handler;
use crate::paths::{self, tilde, which};
use crate::terminal::detect_terminal;
use crate::vscode;

pub fn report() -> String {
    let cfg = Config::load_readonly();
    let mut lines = vec![format!("{} {}", paths::APP_NAME, paths::VERSION)];
    let distro = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|s| s.trim_matches('"').to_string()))
        .unwrap_or_else(|| "unknown".into());
    lines.push(format!("Distro:          {distro}"));
    let env = |k: &str| std::env::var(k).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "?".into());
    lines.push(format!("Desktop:         {} ({} session)", env("XDG_CURRENT_DESKTOP"), env("XDG_SESSION_TYPE")));
    lines.push(format!("Shell:           {}", env("SHELL")));
    lines.push(format!(
        "Terminal:        {}",
        detect_terminal(&cfg.settings).map(|t| t.describe()).unwrap_or_else(|| "none found".into())
    ));
    lines.push(format!("Claude Code:     {}", find_cli(&cfg.settings).unwrap_or_else(|| "not found".into())));
    lines.push(format!(
        "Claude Desktop:  {}",
        find_desktop(&cfg.settings).map(|d| d.join(" ")).unwrap_or_else(|| "not found".into())
    ));
    let vs: Vec<String> =
        vscode::installed().iter().map(|v| format!("{} ({}, {})", v.name, tilde(&v.config), tilde(&v.ext))).collect();
    lines.push(format!("VS Code:         {}", if vs.is_empty() { "not found".into() } else { vs.join("; ") }));
    lines.push(format!(
        "xdg-mime:        {}",
        if which("xdg-mime").is_some() {
            let h = xdg_default_handler();
            format!("yes, claude:// -> {}", if h.is_empty() { "nothing".into() } else { h })
        } else {
            "missing (install xdg-utils)".into()
        }
    ));
    lines.push(format!("~/.local/bin on PATH: {}", if paths::bin_on_path() { "yes" } else { "no" }));
    lines.push(format!(
        "Profiles:        {} ({})",
        cfg.profiles.len(),
        cfg.profiles.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(", ")
    ));
    lines.join("\n")
}
