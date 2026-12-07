// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! Separate taskbar entries for each profile's Claude Desktop on KDE Plasma (Wayland).
//!
//! Claude Desktop gives every window the same app id (com.anthropic.Claude), so taskbars group all
//! profiles together under one "Claude". Plasma's window rules can give a window a different app
//! (desktop file), but the rule needs something to tell the windows apart. On Wayland, KWin names a
//! window's "resource" after the program file that opened it, so each profile runs Claude Desktop from
//! its own copy of the program file (`claude-desktop-work`, ...), in a folder that otherwise links to
//! the real install. A rule per profile then maps that name to the profile's own (hidden) desktop
//! file, which carries "Claude (Work)" and the profile's colored icon.
//!
//! Nothing of Claude Desktop is changed: the copy is byte-for-byte the same program, and it's made
//! again whenever Claude Desktop is updated. On btrfs and XFS the copy shares its disk space with the
//! original; elsewhere it takes as much space as the program (about 225 MB).

use crate::config::{Config, Profile, Settings};
use crate::paths;
use crate::process;
use std::path::{Path, PathBuf};
use std::time::Duration;

const RULES_FILE: &str = "kwinrulesrc";

/// Whether this session is KDE Plasma 6 on Wayland, where this works.
pub fn supported() -> bool {
    let kde =
        std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').any(|d| d.eq_ignore_ascii_case("KDE"));
    let wayland = std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland")
        || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let plasma6 = std::env::var("KDE_SESSION_VERSION").map_or(true, |v| v.trim() == "6");
    kde && wayland && plasma6
}

pub fn active(settings: &Settings) -> bool {
    settings.separate_taskbar && supported()
}

fn rule_group(profile_id: &str) -> String {
    format!("{}-{profile_id}", paths::APP_ID)
}

/// The hidden desktop file the rule points windows at.
pub fn window_entry_id(profile_id: &str) -> String {
    format!("{}-window-{profile_id}", paths::APP_ID)
}

fn window_entry_path(profile_id: &str) -> PathBuf {
    paths::apps_dir().join(format!("{}.desktop", window_entry_id(profile_id)))
}

/// Name of the profile's copy of the program; KWin shows it as the window's resource name.
pub fn program_name(profile_id: &str) -> String {
    format!("claude-desktop-{profile_id}")
}

pub fn copies_dir() -> PathBuf {
    paths::data_home().join(paths::APP_ID).join("desktop")
}

/// Whether a running program is one of our copies (for telling Claude Desktop apart from its helpers).
pub fn is_copy(exe: &str) -> bool {
    // Copies started before the app was renamed run from the old folder.
    let old = paths::data_home().join(paths::OLD_ID).join("desktop").display().to_string();
    let dir = copies_dir().display().to_string();
    (exe.starts_with(&dir) || exe.starts_with(&old))
        && Path::new(exe).file_name().is_some_and(|n| n.to_string_lossy().starts_with("claude-desktop-"))
}

/// The real Claude Desktop program file, if it's a single Electron program we can run from a copy.
fn real_program(argv: &[String]) -> Option<PathBuf> {
    if argv.len() != 1 {
        return None;
    }
    let exe = std::fs::canonicalize(&argv[0]).ok()?;
    let mut head = [0u8; 4];
    let ok = std::fs::File::open(&exe).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)).is_ok();
    let dir = exe.parent()?;
    (ok && head == *b"\x7fELF" && dir.join("resources/app.asar").exists()).then_some(exe)
}

fn stamp(p: &Path) -> String {
    let m = std::fs::metadata(p).ok();
    let t = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    format!("{} {} {}", p.display(), m.map(|m| m.len()).unwrap_or(0), t.map(|t| t.as_secs()).unwrap_or(0))
}

/// Make (or refresh) the profile's copy and return the command to run instead of `argv`.
pub fn program_for(profile: &Profile, argv: &[String]) -> Result<Vec<String>, String> {
    let real = real_program(argv).ok_or("Claude Desktop isn't a single program file here")?;
    let src_dir = real.parent().unwrap();
    let dir = copies_dir().join(&profile.id);
    let exe = dir.join(program_name(&profile.id));
    let stamp_file = dir.join(".source");
    let want = stamp(&real);
    if std::fs::read_to_string(&stamp_file).ok().as_deref() == Some(want.as_str()) && exe.is_file() {
        return Ok(vec![exe.display().to_string()]);
    }
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("Couldn't clear {}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(src_dir).map_err(|e| e.to_string())?.flatten() {
        if e.path() != real {
            std::os::unix::fs::symlink(e.path(), dir.join(e.file_name())).map_err(|e| e.to_string())?;
        }
    }
    let tmp = dir.join(".copying");
    let argv: Vec<String> = ["cp", "--reflink=auto", "--preserve=mode"]
        .iter()
        .map(|s| s.to_string())
        .chain([real.display().to_string(), tmp.display().to_string()])
        .collect();
    let out = process::run(&argv, None, Duration::from_secs(180))
        .map_err(|e| format!("Couldn't copy Claude Desktop: {e:?}"))?;
    if out.status != Some(0) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("Couldn't copy Claude Desktop: {}", out.stderr.trim()));
    }
    std::fs::rename(&tmp, &exe).map_err(|e| e.to_string())?;
    std::fs::write(&stamp_file, want).map_err(|e| e.to_string())?;
    paths::log(&format!("kde: made {} for separate taskbar entries", exe.display()));
    Ok(vec![exe.display().to_string()])
}

// ---- KWin rules file -------------------------------------------------------------------------

/// A minimal INI document: the lines before the first group, then each group's header and lines.
struct Ini {
    head: Vec<String>,
    groups: Vec<(String, Vec<String>)>,
}

impl Ini {
    fn parse(text: &str) -> Ini {
        let mut ini = Ini { head: Vec::new(), groups: Vec::new() };
        for line in text.lines() {
            let t = line.trim();
            if t.starts_with('[') && t.ends_with(']') {
                ini.groups.push((t[1..t.len() - 1].to_string(), Vec::new()));
            } else if let Some(g) = ini.groups.last_mut() {
                g.1.push(line.to_string());
            } else {
                ini.head.push(line.to_string());
            }
        }
        ini
    }

    fn render(&self) -> String {
        let mut out = self.head.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        for (name, lines) in &self.groups {
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str(&format!("[{name}]\n"));
            for l in lines {
                out.push_str(l);
                out.push('\n');
            }
        }
        while out.ends_with("\n\n") {
            out.pop();
        }
        out
    }

    fn get(&self, group: &str, key: &str) -> Option<String> {
        let (_, lines) = self.groups.iter().find(|(n, _)| n == group)?;
        lines.iter().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_string()))
    }

    fn set(&mut self, group: &str, key: &str, value: &str) {
        if !self.groups.iter().any(|(n, _)| n == group) {
            self.groups.push((group.to_string(), Vec::new()));
        }
        let (_, lines) = self.groups.iter_mut().find(|(n, _)| n == group).unwrap();
        let line = format!("{key}={value}");
        if let Some(l) = lines.iter_mut().find(|l| l.split_once('=').is_some_and(|(k, _)| k.trim() == key)) {
            *l = line;
        } else {
            // keep a trailing blank line last
            let at = lines.iter().rposition(|l| !l.trim().is_empty()).map_or(0, |i| i + 1);
            lines.insert(at, line);
        }
    }

    fn remove_group(&mut self, group: &str) {
        self.groups.retain(|(n, _)| n != group);
    }
}

/// Whether KWin's rules include one of ours (also from before the app was renamed).
fn has_ours(text: &str) -> bool {
    text.contains("(made by PFC)") || text.contains("(made by Claude Profiles)")
}

fn rules_path() -> PathBuf {
    paths::config_home().join(RULES_FILE)
}

/// The desktop file a profile's windows belong to: its app menu entry when it has one (so a launcher
/// pinned from the menu and the open window are one taskbar entry), else a hidden one made here.
fn app_for(p: &Profile) -> String {
    if p.menu_entry { format!("{}-{}", paths::APP_ID, p.id) } else { window_entry_id(&p.id) }
}

fn rule_lines(p: &Profile) -> Vec<(&'static str, String)> {
    vec![
        ("Description", format!("Claude ({}) as its own app (made by PFC)", p.name)),
        ("desktopfile", app_for(p)),
        ("desktopfilerule", "2".into()),
        // "<resource name> <app id>", the program copy's name first
        // (KDE's config reader drops a trailing space, so the separator is written as "[ ]")
        ("wmclass", format!("^{}[ ]", program_name(&p.id))),
        ("wmclasscomplete", "true".into()),
        ("wmclassmatch", "3".into()),
    ]
}

/// Ask KWin to read its rules again.
fn reload_kwin() {
    for argv in [
        vec!["qdbus6", "org.kde.KWin", "/KWin", "reconfigure"],
        vec!["dbus-send", "--session", "--type=signal", "/KWin", "org.kde.KWin.reloadConfig"],
    ] {
        if paths::which(argv[0]).is_some() {
            let argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
            if process::run(&argv, None, Duration::from_secs(5)).is_ok_and(|o| o.status == Some(0)) {
                return;
            }
        }
    }
}

/// Write `profiles`' rules and remove every other rule of ours. Changes nothing else in the file.
fn write_rules(profiles: &[&Profile]) {
    let path = rules_path();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut ini = Ini::parse(&text);
    let prefixes = [format!("{}-", paths::APP_ID), format!("{}-", paths::OLD_ID)];
    let ours: Vec<String> = profiles.iter().map(|p| rule_group(&p.id)).collect();
    let stale: Vec<String> = ini
        .groups
        .iter()
        .map(|(n, _)| n.clone())
        .filter(|n| prefixes.iter().any(|p| n.starts_with(p)) && !ours.contains(n))
        .collect();
    for g in &stale {
        ini.remove_group(g);
    }
    for p in profiles {
        let g = rule_group(&p.id);
        for (k, v) in rule_lines(p) {
            ini.set(&g, k, &v);
        }
    }
    let mut order: Vec<String> = ini
        .get("General", "Order")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !stale.contains(s))
        .collect();
    for g in &ours {
        if !order.contains(g) {
            order.push(g.clone());
        }
    }
    if !order.is_empty() || ini.groups.iter().any(|(n, _)| n == "General") {
        ini.set("General", "Order", &order.join(","));
    }
    // Put [General] first, as KWin writes it.
    if let Some(i) = ini.groups.iter().position(|(n, _)| n == "General") {
        let g = ini.groups.remove(i);
        ini.groups.insert(0, g);
    }
    let new = ini.render();
    if new != text {
        let tmp = path.with_extension("pfc-linux.tmp");
        if std::fs::write(&tmp, &new).and_then(|_| std::fs::rename(&tmp, &path)).is_ok() {
            paths::log(&format!("kde: updated window rules ({} of ours)", ours.len()));
            reload_kwin();
        }
    }
}

fn write_window_entry(p: &Profile) {
    let me = crate::desktop::self_command();
    let mut exec = me.clone();
    exec.extend(["--launch-desktop".to_string(), p.id.clone()]);
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Claude ({name})\nComment=Claude Desktop with the {name} profile\n\
         Exec={exec}\nIcon={icon}\nNoDisplay=true\nTerminal=false\n{mark}\n",
        name = p.name,
        exec = crate::quote::desktop_exec(&exec),
        icon = crate::icons::menu_icon(p),
        mark = paths::MANAGED_MARK,
    );
    let path = window_entry_path(&p.id);
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
        let _ = std::fs::create_dir_all(paths::apps_dir());
        let _ = std::fs::write(&path, text);
    }
}

fn remove_window_entries(keep: &[String]) {
    let prefix = format!("{}-window-", paths::APP_ID);
    let Ok(entries) = std::fs::read_dir(paths::apps_dir()) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if let Some(id) = name.strip_prefix(&prefix).and_then(|n| n.strip_suffix(".desktop")) {
            if !keep.iter().any(|k| k == id) && crate::integrations::is_managed(&e.path()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

fn remove_copies(keep: &[String]) {
    let Ok(entries) = std::fs::read_dir(copies_dir()) else { return };
    for e in entries.flatten() {
        if !keep.iter().any(|k| *k == e.file_name().to_string_lossy()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Bring rules, window entries and program copies in line with the profiles and the setting.
pub fn sync(cfg: &Config) {
    let on = active(&cfg.settings);
    let profiles: Vec<&Profile> = if on { cfg.profiles.iter().filter(|p| p.use_desktop).collect() } else { Vec::new() };
    let ids: Vec<String> = profiles.iter().map(|p| p.id.clone()).collect();
    let hidden: Vec<String> = profiles.iter().filter(|p| !p.menu_entry).map(|p| p.id.clone()).collect();
    for p in profiles.iter().filter(|p| !p.menu_entry) {
        write_window_entry(p);
    }
    remove_window_entries(&hidden);
    remove_copies(&ids);
    // Only touch KWin's rules on KDE, or to take ours out again.
    if on || rules_path().exists() && std::fs::read_to_string(rules_path()).is_ok_and(|t| has_ours(&t)) {
        write_rules(&profiles);
    }
}

/// Remove everything this module made.
pub fn remove_all() {
    remove_window_entries(&[]);
    let _ = std::fs::remove_dir_all(copies_dir());
    if std::fs::read_to_string(rules_path()).is_ok_and(|t| has_ours(&t)) {
        write_rules(&[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_keeps_other_rules() {
        let text = "[General]\nOrder=cs2\n\n[cs2]\nDescription=CS2\nwmclass=cs2\n";
        let mut ini = Ini::parse(text);
        assert_eq!(ini.render(), text);
        ini.set("pfc-linux-work", "wmclass", "^claude-desktop-work[ ]");
        ini.set("General", "Order", "cs2,pfc-linux-work");
        let out = ini.render();
        assert!(out.contains("[cs2]\nDescription=CS2\nwmclass=cs2\n"));
        assert!(out.contains("Order=cs2,pfc-linux-work\n\n[cs2]"));
        assert!(out.ends_with("wmclass=cs2\n\n[pfc-linux-work]\nwmclass=^claude-desktop-work[ ]\n"));
        ini.remove_group("pfc-linux-work");
        ini.set("General", "Order", "cs2");
        assert_eq!(ini.render(), text);
    }
}
