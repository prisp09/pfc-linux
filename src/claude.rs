// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! Finding Claude Code and Claude Desktop, per-profile environments and sign-in status.

use crate::config::{Profile, Settings};
use crate::paths::{self, expand, home, which};
use crate::process::{self, Env};
use crate::quote;
use serde_json::Value;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

static SHELL_WHICH: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

pub fn clear_shell_cache() {
    *SHELL_WHICH.lock().unwrap() = None;
}

fn env_shell() -> String {
    std::env::var("SHELL").unwrap_or_default()
}

/// Ask the user's login shell where a command is. Catches PATH entries that only exist in shell
/// config (fish_add_path in config.fish, ~/.zshrc, ~/.bashrc), which apps started from the
/// desktop menu don't see.
pub fn login_shell_which(cmd: &str) -> Option<String> {
    if let Some(cache) = SHELL_WHICH.lock().unwrap().as_ref() {
        if let Some(v) = cache.get(cmd) {
            return v.clone();
        }
    }
    let shell = env_shell();
    let base = Path::new(&shell).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let q = quote::sh(cmd);
    let argv: Option<Vec<String>> = match base.as_str() {
        "fish" => Some(vec![shell.clone(), "-l".into(), "-c".into(), format!("command -v {q}")]),
        "zsh" | "bash" => Some(vec![shell.clone(), "-lic".into(), format!("command -v {q}")]),
        _ => None,
    };
    let mut found = None;
    if let Some(argv) = argv {
        if which(&shell).is_some() {
            if let Ok(out) = process::run(&argv, None, Duration::from_secs(8)) {
                found = out
                    .stdout
                    .lines()
                    .rev()
                    .map(str::trim)
                    .find(|l| l.starts_with('/') && paths::is_executable(Path::new(l)))
                    .map(String::from);
            }
        }
    }
    SHELL_WHICH.lock().unwrap().get_or_insert_with(HashMap::new).insert(cmd.into(), found.clone());
    found
}

pub fn find_cli(settings: &Settings) -> Option<String> {
    if !settings.claude_cli.trim().is_empty() {
        let p = expand(settings.claude_cli.trim());
        return p.exists().then(|| p.display().to_string());
    }
    if let Some(p) = which("claude") {
        return Some(p.display().to_string());
    }
    for c in [home().join(".local/bin/claude"), home().join(".claude/local/claude")] {
        if c.exists() {
            return Some(c.display().to_string());
        }
    }
    login_shell_which("claude")
}

fn glob_home(dir: &str, matches: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(home().join(dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| matches(&e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

/// The command line that starts Claude Desktop, or None.
pub fn find_desktop(settings: &Settings) -> Option<Vec<String>> {
    if !settings.desktop_cmd.trim().is_empty() {
        let mut parts = quote::split(&settings.desktop_cmd)?;
        if parts.is_empty() {
            return None;
        }
        let exe = which(&parts[0]).or_else(|| {
            let p = expand(&parts[0]);
            p.exists().then_some(p)
        })?;
        parts[0] = exe.display().to_string();
        return Some(parts);
    }
    for c in [
        "claude-desktop",
        "claude-desktop-bin",
        "claude-desktop-unofficial",
        "/usr/bin/claude-desktop",
        "/opt/Claude/claude-desktop",
        "/opt/claude-desktop/claude-desktop",
    ] {
        if let Some(p) = which(c) {
            return Some(vec![p.display().to_string()]);
        }
    }
    let lower = |n: &str| n.to_lowercase();
    let patterns: [(&str, Box<dyn Fn(&str) -> bool>); 4] = [
        ("Applications", Box::new(move |n: &str| lower(n).contains("laude") && lower(n).ends_with(".appimage"))),
        (".local/bin", Box::new(|n: &str| n.contains("laude") && n.contains("esktop") && n.ends_with(".AppImage"))),
        ("AppImages", Box::new(|n: &str| n.contains("laude") && n.ends_with(".AppImage"))),
        ("Downloads", Box::new(|n: &str| n.contains("laude") && n.contains("esktop") && n.ends_with(".AppImage"))),
    ];
    for (dir, m) in patterns.iter() {
        if let Some(p) = glob_home(dir, m).pop() {
            return Some(vec![p.display().to_string()]);
        }
    }
    None
}

/// The icon of the installed Claude Desktop app, for menu entries.
pub fn desktop_icon_name() -> String {
    for d in [paths::apps_dir(), "/usr/share/applications".into(), "/usr/local/share/applications".into()] {
        for name in [
            "com.anthropic.Claude.desktop",
            "claude-desktop.desktop",
            "claude.desktop",
            "com.anthropic.claude.desktop",
            "claude-desktop-unofficial.desktop",
        ] {
            if let Ok(text) = std::fs::read_to_string(d.join(name)) {
                if let Some(icon) = text.lines().find_map(|l| l.strip_prefix("Icon=")) {
                    return icon.trim().to_string();
                }
            }
        }
    }
    paths::APP_ID.into()
}

// ---- environment per profile ------------------------------------------------------------

pub fn profile_env(profile: &Profile, settings: &Settings, base: Option<Env>) -> Env {
    let mut env = base.unwrap_or_else(process::current_env);
    env.remove(&OsString::from("CLAUDE_CONFIG_DIR"));
    if !profile.cli_dir.is_empty() {
        env.insert("CLAUDE_CONFIG_DIR".into(), expand(&profile.cli_dir).into());
    }
    if settings.disable_cli_autoupdate {
        env.insert("DISABLE_AUTOUPDATER".into(), "1".into());
    }
    env
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Posix,
    Fish,
    Nu,
}

impl Shell {
    pub fn label(self) -> &'static str {
        match self {
            Shell::Posix => "bash/zsh",
            Shell::Fish => "fish",
            Shell::Nu => "nushell",
        }
    }
}

/// The user's shell: fish, nushell, or POSIX (bash, zsh, dash...).
pub fn user_shell() -> Shell {
    let mut shell = env_shell();
    if shell.is_empty() {
        shell = passwd_shell().unwrap_or_default();
    }
    match Path::new(&shell).file_name().map(|s| s.to_string_lossy().to_string()).as_deref() {
        Some("fish") => Shell::Fish,
        Some("nu" | "nushell") => Shell::Nu,
        _ => Shell::Posix,
    }
}

fn passwd_shell() -> Option<String> {
    let user = std::env::var("USER").ok()?;
    let text = std::fs::read_to_string("/etc/passwd").ok()?;
    text.lines().find(|l| l.starts_with(&format!("{user}:"))).and_then(|l| l.rsplit(':').next()).map(String::from)
}

/// Commands that make a shell use this profile.
pub fn shell_exports(profile: &Profile, settings: &Settings, shell: Shell) -> Vec<String> {
    let target = (!profile.cli_dir.is_empty()).then(|| expand(&profile.cli_dir).display().to_string());
    let noupd = settings.disable_cli_autoupdate;
    let mut lines = Vec::new();
    match shell {
        Shell::Fish => {
            lines.push(match &target {
                Some(t) => format!("set -gx CLAUDE_CONFIG_DIR {}", quote::fish(t)),
                None => "set -e CLAUDE_CONFIG_DIR".into(),
            });
            if noupd {
                lines.push("set -gx DISABLE_AUTOUPDATER 1".into());
            }
        }
        Shell::Nu => {
            lines.push(match &target {
                Some(t) => format!("$env.CLAUDE_CONFIG_DIR = {}", Value::String(t.clone())),
                None => "hide-env -i CLAUDE_CONFIG_DIR".into(),
            });
            if noupd {
                lines.push("$env.DISABLE_AUTOUPDATER = \"1\"".into());
            }
        }
        Shell::Posix => {
            lines.push(match &target {
                Some(t) => format!("export CLAUDE_CONFIG_DIR={}", quote::sh(t)),
                None => "unset CLAUDE_CONFIG_DIR".into(),
            });
            if noupd {
                lines.push("export DISABLE_AUTOUPDATER=1".into());
            }
        }
    }
    lines
}

// ---- sign-in status ----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Default)]
pub enum SignIn {
    #[default]
    Unknown,
    In,
    Out,
    NoCli,
    Error(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    pub state: SignIn,
    pub email: String,
    pub org: String,
    pub method: String,
    pub config_dir: String,
}

impl Status {
    fn of(state: SignIn) -> Status {
        Status { state, ..Default::default() }
    }
}

/// First string value in a (nested) object whose key contains one of the needles.
fn find_key(v: &Value, needles: &[&str]) -> String {
    if let Value::Object(m) = v {
        for (k, val) in m {
            if let Value::String(s) = val {
                if !s.is_empty() && needles.iter().any(|n| k.to_lowercase().contains(n)) {
                    return s.clone();
                }
            }
        }
        for val in m.values() {
            let f = find_key(val, needles);
            if !f.is_empty() {
                return f;
            }
        }
    }
    String::new()
}

fn parse_text(out: &str) -> HashMap<String, String> {
    let mut info = HashMap::new();
    for line in out.lines() {
        let t = line.trim_start();
        if let Some((k, v)) = t.split_once(':') {
            let k = k.trim();
            let ok = k.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && k.chars().all(|c| c.is_ascii_alphabetic() || c == ' ');
            if ok && !v.trim().is_empty() {
                info.insert(k.to_lowercase(), v.trim().to_string());
            }
        }
    }
    info
}

/// Ask Claude Code who is signed in for this profile.
pub fn cli_status(profile: &Profile, settings: &Settings) -> Status {
    let Some(cli) = find_cli(settings) else { return Status::of(SignIn::NoCli) };
    let env = profile_env(profile, settings, None);
    let run = |extra: &[&str]| {
        let mut argv = vec![cli.clone(), "auth".into(), "status".into()];
        argv.extend(extra.iter().map(|s| s.to_string()));
        process::run(&argv, Some(&env), Duration::from_secs(25))
    };
    let first = match run(&[]) {
        Ok(o) => o,
        Err(process::RunError::Timeout) => return Status::of(SignIn::Error("Timed out asking Claude Code".into())),
        Err(e) => return Status::of(SignIn::Error(e.to_string())),
    };
    let text_info = |extra: &[&str]| -> (Option<i32>, String, HashMap<String, String>) {
        match run(extra) {
            Ok(o) => {
                let all = format!("{}\n{}", o.stdout, o.stderr);
                let info = parse_text(&all);
                (o.status, all, info)
            }
            Err(_) => (None, String::new(), HashMap::new()),
        }
    };
    if let Ok(data @ Value::Object(_)) = serde_json::from_str::<Value>(&first.stdout) {
        if let Some(li) = data.get("loggedIn") {
            let mut st = Status {
                state: if li.as_bool().unwrap_or(false) { SignIn::In } else { SignIn::Out },
                email: find_key(&data, &["email"]),
                org: find_key(&data, &["orgname", "organizationname", "organization"]),
                method: find_key(&data, &["subscription", "authmethod"]),
                config_dir: data.get("configDirectory").and_then(Value::as_str).unwrap_or("").into(),
            };
            if st.state == SignIn::Out || !st.email.is_empty() {
                return st;
            }
            // signed in but the JSON had no email: ask for the readable version too
            let (_, _, info) = text_info(&["--text"]);
            for (field, key) in
                [(&mut st.email, "email"), (&mut st.org, "organization"), (&mut st.method, "login method")]
            {
                if let Some(v) = info.get(key) {
                    *field = v.clone();
                }
            }
            return st;
        }
    }
    // Older versions: readable text only
    let (code, all, info) = text_info(&["--text"]);
    if code == Some(0) {
        return Status {
            state: SignIn::In,
            email: info.get("email").cloned().unwrap_or_default(),
            org: info.get("organization").cloned().unwrap_or_default(),
            method: info.get("login method").cloned().unwrap_or_default(),
            config_dir: String::new(),
        };
    }
    let low = all.to_lowercase();
    if low.contains("unknown option") || low.contains("unknown command") {
        return Status::of(SignIn::Error("This Claude Code version is too old. Run 'claude update'.".into()));
    }
    Status::of(SignIn::Out)
}
