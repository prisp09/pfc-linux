// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! Profiles and settings, stored in ~/.config/pfc-linux/profiles.json.
//! The file format is the same one the Python version (1.x) wrote, so upgrades keep profiles.

use crate::paths::{self, conf_dir, conf_file, config_home, expand, home, tilde};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;

pub const COLORS: [&str; 8] = ["#c96442", "#2f7d6d", "#3b6fb6", "#8a5cc2", "#c2416b", "#b8860b", "#4a7c3a", "#6b7280"];

/// Profile slugs that would clash with real commands (claude-desktop, pfc-linux, ...).
pub const RESERVED_SLUGS: [&str; 6] = ["desktop", "profiles", "code", "cli", "app", "bin"];

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    /// Empty = auto-detect.
    #[serde(default)]
    pub claude_cli: String,
    #[serde(default)]
    pub desktop_cmd: String,
    /// Empty = auto-detect, a name from the terminal list, or "custom".
    #[serde(default)]
    pub terminal: String,
    /// e.g. "myterm --exec {script}"
    #[serde(default)]
    pub terminal_custom: String,
    #[serde(default)]
    pub disable_cli_autoupdate: bool,
    #[serde(default = "yes")]
    pub route_signin: bool,
    #[serde(default)]
    pub prev_url_handler: String,
    /// Empty = auto-detect, or a display name of an installed VS Code variant.
    #[serde(default)]
    pub vscode: String,
    #[serde(default = "yes")]
    pub vscode_color_titlebar: bool,
    /// KDE Plasma: show each profile's Claude Desktop as its own app in the taskbar.
    #[serde(default = "yes")]
    pub separate_taskbar: bool,
    /// "light" (default), "dark" or "system".
    #[serde(default)]
    pub theme: String,
    /// Keys written by other versions, kept as they are.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        serde_json::from_str("{}").expect("defaults")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub color: String,
    #[serde(default = "yes")]
    pub use_cli: bool,
    /// Empty = the normal ~/.claude.
    #[serde(default)]
    pub cli_dir: String,
    #[serde(default = "yes")]
    pub use_desktop: bool,
    /// Empty = the normal Claude Desktop folder.
    #[serde(default)]
    pub desktop_dir: String,
    #[serde(default = "yes")]
    pub link_code_tab: bool,
    #[serde(default)]
    pub workdir: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub shell_command: bool,
    #[serde(default = "yes")]
    pub use_vscode: bool,
    #[serde(default)]
    pub vscode_command: String,
    #[serde(default)]
    pub vscode_shell_command: bool,
    #[serde(default)]
    pub menu_entry: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Profile {
    pub fn new(name: &str, default: bool, color: Option<&str>) -> Profile {
        let slug = slugify(name);
        Profile {
            id: slug.clone(),
            name: name.to_string(),
            color: color.unwrap_or(COLORS[0]).to_string(),
            use_cli: true,
            cli_dir: if default { String::new() } else { format!("~/.claude-{slug}") },
            use_desktop: true,
            desktop_dir: if default { String::new() } else { tilde(&config_home().join(format!("Claude-{slug}"))) },
            link_code_tab: true,
            workdir: "~".into(),
            command: format!("claude-{slug}"),
            shell_command: false,
            use_vscode: true,
            vscode_command: format!("code-{slug}"),
            vscode_shell_command: false,
            menu_entry: false,
            extra: Map::new(),
        }
    }

    /// The terminal command that runs Claude Code with this profile.
    pub fn command_name(&self) -> String {
        let c = self.command.trim();
        if c.is_empty() { format!("claude-{}", self.id) } else { c.to_string() }
    }

    pub fn vscode_command_name(&self) -> String {
        let c = self.vscode_command.trim();
        if c.is_empty() { format!("code-{}", self.id) } else { c.to_string() }
    }

    /// The folder Claude Code uses for this profile (the normal one if not set).
    pub fn cli_path(&self) -> std::path::PathBuf {
        expand(if self.cli_dir.is_empty() { paths::DEFAULT_CLI_DIR } else { &self.cli_dir })
    }

    pub fn desktop_path(&self) -> std::path::PathBuf {
        if self.desktop_dir.is_empty() { expand(&paths::default_desktop_dir()) } else { expand(&self.desktop_dir) }
    }

    pub fn workdir_path(&self) -> std::path::PathBuf {
        expand(if self.workdir.trim().is_empty() { "~" } else { self.workdir.trim() })
    }

    /// The normal Claude setup: no separate folders.
    pub fn is_default_setup(&self) -> bool {
        self.cli_dir.is_empty() && self.desktop_dir.is_empty()
    }
}

pub fn slugify(name: &str) -> String {
    let mut s = String::new();
    let mut dash = false;
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            s.push(c);
            dash = false;
        } else if !dash {
            s.push('-');
            dash = true;
        }
    }
    let mut s = s.trim_matches('-').to_string();
    if s.is_empty() {
        s = "profile".into();
    }
    if RESERVED_SLUGS.contains(&s.as_str()) {
        s.push_str("-profile");
    }
    s
}

fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Find Claude Code config folders made by other tools/scripts, e.g. ~/.claude-work.
pub fn discover_existing() -> Vec<Profile> {
    let mut dirs: Vec<_> = fs::read_dir(home())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            (name.starts_with(".claude-") && name != ".claude-profiles" && e.path().is_dir()).then_some(name)
        })
        .collect();
    dirs.sort();
    let mut found = Vec::new();
    for name in dirs {
        let d = home().join(&name);
        if ![".claude.json", ".credentials.json", "settings.json", "projects"].iter().any(|f| d.join(f).exists()) {
            continue;
        }
        let suffix = &name[".claude-".len()..];
        let mut p = Profile::new(&title_case(&suffix.replace(['-', '_'], " ")), false, None);
        p.cli_dir = tilde(&d);
        p.desktop_dir = tilde(&config_home().join(format!("Claude-{suffix}")));
        found.push(p);
    }
    found
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FileFormat {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    settings: Settings,
    #[serde(default)]
    profiles: Vec<Profile>,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    pub first_run: bool,
}

impl Config {
    /// Load the profiles; on first run, create them (and save) from what's on this computer.
    pub fn load() -> Config {
        Self::load_inner(true)
    }

    /// Like load(), but never writes anything (for --doctor and --list).
    pub fn load_readonly() -> Config {
        Self::load_inner(false)
    }

    fn load_inner(save_first_run: bool) -> Config {
        let parsed = fs::read_to_string(conf_file()).ok().and_then(|t| serde_json::from_str::<FileFormat>(&t).ok());
        match parsed {
            Some(f) => {
                let mut profiles = f.profiles;
                for p in &mut profiles {
                    // fill in values added in later versions
                    if p.id.is_empty() {
                        p.id = slugify(&p.name);
                    }
                    if p.name.is_empty() {
                        p.name = "Profile".into();
                    }
                    if p.color.is_empty() {
                        p.color = COLORS[0].into();
                    }
                    if p.workdir.is_empty() {
                        p.workdir = "~".into();
                    }
                    if p.command.is_empty() {
                        p.command = format!("claude-{}", p.id);
                    }
                    if p.vscode_command.is_empty() {
                        p.vscode_command = format!("code-{}", slugify(&p.name));
                    }
                }
                Config { settings: f.settings, profiles, first_run: false }
            }
            None => {
                let mut default = Profile::new("Personal", true, None);
                default.id = "default".into();
                let mut cfg = Config { settings: Settings::default(), profiles: vec![default], first_run: true };
                for (i, mut p) in discover_existing().into_iter().enumerate() {
                    p.id = cfg.unique_id(&p.id);
                    p.color = COLORS[(i + 1) % COLORS.len()].into();
                    cfg.profiles.push(p);
                }
                if save_first_run {
                    let _ = cfg.save();
                }
                cfg
            }
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        fs::create_dir_all(conf_dir())?;
        let data = FileFormat { version: 1, settings: self.settings.clone(), profiles: self.profiles.clone() };
        let text = serde_json::to_string_pretty(&data).map_err(std::io::Error::other)?;
        let tmp = conf_file().with_extension("tmp");
        fs::write(&tmp, text)?;
        fs::rename(tmp, conf_file())
    }

    pub fn get(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Profile> {
        self.profiles.iter_mut().find(|p| p.id == id)
    }

    pub fn unique_id(&self, base: &str) -> String {
        let mut id = base.to_string();
        let mut n = 2;
        while self.profiles.iter().any(|p| p.id == id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    }

    /// A color no other profile uses yet.
    pub fn next_color(&self) -> String {
        COLORS
            .iter()
            .find(|c| !self.profiles.iter().any(|p| p.color == **c))
            .unwrap_or(&COLORS[self.profiles.len() % COLORS.len()])
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slugs() {
        assert_eq!(slugify("Client X!"), "client-x");
        assert_eq!(slugify("Desktop"), "desktop-profile");
        assert_eq!(slugify("***"), "profile");
    }
    #[test]
    fn reads_python_format() {
        let f: FileFormat = serde_json::from_str(
            r#"{"version":1,"settings":{"terminal":"kitty","future":1},"profiles":[{"id":"work","name":"Work","cli_dir":"~/.claude-work"}]}"#,
        )
        .unwrap();
        assert_eq!(f.settings.terminal, "kitty");
        assert!(f.settings.route_signin);
        assert_eq!(f.settings.extra["future"], 1);
        assert!(f.profiles[0].use_cli);
    }
}
