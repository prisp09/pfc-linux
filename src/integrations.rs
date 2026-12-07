// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! Terminal commands (~/.local/bin/claude-work) and app-menu entries.

use crate::claude::{Shell, shell_exports};
use crate::config::{Config, Profile, Settings};
use crate::desktop::{self, self_command};
use crate::paths::{self, tilde, which};
use crate::quote;
use crate::vscode;
use std::path::{Path, PathBuf};

/// Names a profile's terminal command may not take: the real Claude commands and this app.
pub const PROTECTED_COMMANDS: [&str; 10] = [
    "claude",
    "claude-desktop",
    "pfc-linux",
    "claude-profiles",
    "claude-desktop-unofficial",
    "code",
    "code-insiders",
    "codium",
    "cursor",
    "code-oss",
];

pub fn is_managed(path: &Path) -> bool {
    match std::fs::read(path) {
        Ok(b) => {
            let head = String::from_utf8_lossy(&b[..b.len().min(400)]);
            head.contains(paths::MANAGED_MARK) || head.contains(paths::OLD_MANAGED_MARK)
        }
        Err(_) => false,
    }
}

pub fn write_executable(path: &Path, text: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text).map_err(|e| format!("Couldn't write {}: {e}", tilde(path)))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())
}

pub fn shell_command_path(profile: &Profile) -> PathBuf {
    paths::bin_dir().join(profile.command_name())
}

fn valid_chars(name: &str) -> bool {
    let mut it = name.chars();
    name.len() <= 64
        && it.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && it.all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
}

/// An error message, or None if the name is fine. `profile_id` is the profile being edited
/// (empty while creating); `other_name` is that profile's other command (must differ).
pub fn validate_command_name(name: &str, profile_id: &str, cfg: &Config, other_name: Option<&str>) -> Option<String> {
    if name.is_empty() {
        return Some("Give the terminal command a name.".into());
    }
    if !valid_chars(name) {
        return Some("Command names can use letters, numbers, - _ . and +, with no spaces.".into());
    }
    if PROTECTED_COMMANDS.contains(&name) {
        return Some(format!(
            "“{name}” is a real program's command, so a profile can't use it. Pick a different name."
        ));
    }
    if other_name == Some(name) {
        return Some("The Claude Code command and the VS Code command need different names.".into());
    }
    for other in &cfg.profiles {
        if !profile_id.is_empty() && other.id == profile_id {
            continue;
        }
        if name == other.command_name() || name == other.vscode_command_name() {
            return Some(format!("“{}” already uses the command {name}.", other.name));
        }
    }
    let ours = paths::bin_dir().join(name);
    if ours.exists() && !is_managed(&ours) {
        return Some(format!("{} already exists and isn't from PFC.", tilde(&ours)));
    }
    if let Some(found) = which(name) {
        if found != ours && !is_managed(&found) {
            return Some(format!(
                "{name} is already a command on this computer ({}). Pick another name.",
                tilde(&found)
            ));
        }
    }
    None
}

pub fn write_shell_command(profile: &Profile, settings: &Settings) -> Result<(), String> {
    let path = shell_command_path(profile);
    if path.exists() && !is_managed(&path) {
        return Err(format!("{} already exists and wasn't made by PFC, so it was left alone.", tilde(&path)));
    }
    std::fs::create_dir_all(paths::bin_dir()).map_err(|e| e.to_string())?;
    let mut lines = vec![
        "#!/bin/sh".to_string(),
        paths::MANAGED_MARK.into(),
        format!("# Runs Claude Code with the \"{}\" profile. Change it in PFC.", profile.name),
    ];
    lines.extend(shell_exports(profile, settings, Shell::Posix));
    lines.push("CLAUDE_BIN=\"$(command -v claude 2>/dev/null || echo \"$HOME/.local/bin/claude\")\"".into());
    lines.push("exec \"$CLAUDE_BIN\" \"$@\"".into());
    write_executable(&path, &(lines.join("\n") + "\n"))
}

pub fn remove_shell_command(profile: &Profile) {
    let path = shell_command_path(profile);
    if path.exists() && is_managed(&path) {
        let _ = std::fs::remove_file(path);
    }
}

pub fn menu_entry_path(profile: &Profile) -> PathBuf {
    paths::apps_dir().join(format!("{}-{}.desktop", paths::APP_ID, profile.id))
}

pub fn menu_label(profile: &Profile) -> String {
    if profile.use_desktop { format!("Claude ({})", profile.name) } else { format!("Claude Code ({})", profile.name) }
}

pub fn write_menu_entry(profile: &Profile, settings: &Settings) -> Result<(), String> {
    std::fs::create_dir_all(paths::apps_dir()).map_err(|e| e.to_string())?;
    let me = self_command();
    let with = |args: &[&str]| {
        let mut v = me.clone();
        v.extend(args.iter().map(|s| s.to_string()));
        quote::desktop_exec(&v)
    };
    let name = &profile.name;
    let mut lines: Vec<String> =
        ["[Desktop Entry]", "Type=Application", "Terminal=false", "Categories=Development;", paths::MANAGED_MARK]
            .iter()
            .map(|s| s.to_string())
            .collect();
    let mut actions: Vec<(&str, String, Vec<&str>)> = Vec::new();
    let has_vscode = profile.use_vscode && profile.use_cli && vscode::detect(settings).is_some();
    if profile.use_desktop {
        lines.push(format!("Name=Claude ({name})"));
        lines.push(format!("Comment=Claude Desktop with the {name} profile"));
        lines.push(format!("Exec={}", with(&["--launch-desktop", &profile.id])));
        // Claude's icon in this profile's color.
        lines.push(format!("Icon={}", crate::icons::menu_icon(profile)));
        if profile.use_cli {
            actions.push(("code", format!("Claude Code in a terminal ({name})"), vec!["--open-code", &profile.id]));
        }
    } else {
        lines.push(format!("Name=Claude Code ({name})"));
        lines.push(format!("Comment=Claude Code in a terminal with the {name} profile"));
        lines.push(format!("Exec={}", with(&["--open-code", &profile.id])));
        lines.push("Icon=utilities-terminal".into());
    }
    if has_vscode {
        actions.push(("vscode", format!("VS Code ({name})"), vec!["--open-vscode", &profile.id]));
    }
    actions.push(("manage", "Manage profiles".into(), vec![]));
    lines.push(format!("Actions={};", actions.iter().map(|a| a.0).collect::<Vec<_>>().join(";")));
    for (key, label, args) in &actions {
        lines.push(String::new());
        lines.push(format!("[Desktop Action {key}]"));
        lines.push(format!("Name={label}"));
        lines.push(format!("Exec={}", with(args)));
    }
    std::fs::write(menu_entry_path(profile), lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    desktop::update_desktop_db();
    Ok(())
}

pub fn remove_menu_entry(profile: &Profile) {
    crate::icons::remove(&profile.id, None);
    let p = menu_entry_path(profile);
    if p.exists() {
        let _ = std::fs::remove_file(p);
        desktop::update_desktop_db();
    }
}

/// Rewrite terminal commands and menu entries after settings or profile changes.
pub fn refresh(cfg: &mut Config) {
    let settings = cfg.settings.clone();
    for p in cfg.profiles.iter_mut() {
        let path = shell_command_path(p);
        let exists = path.exists() && is_managed(&path);
        let r = (|| -> Result<(), String> {
            if p.use_cli && (p.shell_command || exists) {
                write_shell_command(p, &settings)?;
                p.shell_command = true;
            } else if !p.use_cli && exists {
                remove_shell_command(p);
                p.shell_command = false;
            }
            let vpath = vscode::command_path(p);
            let vexists = vpath.exists() && is_managed(&vpath);
            if p.use_vscode && (p.vscode_shell_command || vexists) {
                vscode::write_command(p)?;
                p.vscode_shell_command = true;
            } else if !p.use_vscode && vexists {
                vscode::remove_command(p);
                p.vscode_shell_command = false;
            }
            if p.menu_entry {
                write_menu_entry(p, &settings)?;
            }
            Ok(())
        })();
        if let Err(e) = r {
            paths::log(&format!("refresh integrations: {e}"));
        }
    }
    let _ = cfg.save();
    crate::kde::sync(cfg);
}

/// Undo everything outside our own config: commands, menu entries, link routing.
/// Sign-ins and data folders are never touched.
pub fn remove_all_shortcuts() -> Vec<String> {
    let mut removed = Vec::new();
    if paths::conf_file().exists() {
        desktop::restore_url_handler(&Config::load());
    }
    let prefix = format!("{}-", paths::APP_ID);
    let checks: [(PathBuf, Box<dyn Fn(&str) -> bool>); 2] = [
        (paths::bin_dir(), Box::new(|_: &str| true)),
        (
            paths::apps_dir(),
            Box::new(move |n: &str| {
                (n.starts_with(&prefix) && n.ends_with(".desktop")) || n == paths::URL_HANDLER_DESKTOP
            }),
        ),
    ];
    for (dir, wanted) in checks.iter() {
        let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.sort();
        for f in files {
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            if wanted(&name) && f.is_file() && is_managed(&f) && std::fs::remove_file(&f).is_ok() {
                removed.push(tilde(&f));
            }
        }
    }
    for p in Config::load_readonly().profiles {
        crate::icons::remove(&p.id, None);
    }
    crate::kde::remove_all();
    desktop::clear_pending();
    desktop::update_desktop_db();
    removed
}
