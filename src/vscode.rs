// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! VS Code and the Claude Code extension.
//!
//! Two ways to pick the Claude account the extension uses:
//!  * Switch: set claudeCode.environmentVariables -> CLAUDE_CONFIG_DIR in your main VS Code
//!    settings (documented by Anthropic; must be an absolute path). Reload the window after.
//!  * Separate window: a second VS Code instance (--user-data-dir) that shares your extensions
//!    folder (--extensions-dir) and gets a copy of your settings each time it opens, with this
//!    profile's Claude account. Several can run at once.

use crate::claude::profile_env;
use crate::config::{Config, Profile, Settings};
use crate::integrations::is_managed;
use crate::jsonc;
use crate::paths::{self, config_home, expand, home, tilde, which};
use crate::process::{self, Env};
use crate::quote;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

pub const ENV_SETTING: &str = "claudeCode.environmentVariables";

/// Files shared with your main VS Code by link (so edits show up everywhere).
const SHARED: [&str; 4] = ["keybindings.json", "tasks.json", "snippets", "mcp.json"];

/// command, display name, fallback config folder name, fallback data folder, install folders.
/// The real folders are read from the editor's own product.json when we can find it, so Arch's
/// `code` (Code - OSS), Microsoft's VS Code, VSCodium and Cursor all land correctly.
const COMMANDS: &[(&str, &str, &str, &str, &[&str])] = &[
    (
        "code",
        "VS Code",
        "Code",
        ".vscode",
        &["/usr/share/code", "/opt/visual-studio-code", "/usr/lib/code", "/usr/lib/code-oss", "/opt/code"],
    ),
    ("code-oss", "Code - OSS", "Code - OSS", ".vscode-oss", &["/usr/lib/code", "/usr/lib/code-oss"]),
    (
        "codium",
        "VSCodium",
        "VSCodium",
        ".vscode-oss",
        &["/usr/share/codium", "/opt/vscodium-bin", "/opt/vscodium", "/usr/lib/vscodium", "/usr/share/vscodium"],
    ),
    ("vscodium", "VSCodium", "VSCodium", ".vscode-oss", &["/usr/share/codium", "/usr/lib/vscodium"]),
    (
        "code-insiders",
        "VS Code Insiders",
        "Code - Insiders",
        ".vscode-insiders",
        &["/usr/share/code-insiders", "/opt/visual-studio-code-insiders"],
    ),
    ("cursor", "Cursor", "Cursor", ".cursor", &["/opt/cursor", "/opt/Cursor", "/usr/share/cursor", "/usr/lib/cursor"]),
];

/// Flatpak id, display name, config folder candidates, extensions folder candidates.
const FLATPAKS: &[(&str, &str, &[&str], &[&str])] = &[
    (
        "com.visualstudio.code",
        "VS Code (Flatpak)",
        &["~/.var/app/com.visualstudio.code/config/Code"],
        &["~/.var/app/com.visualstudio.code/data/vscode/extensions", "~/.vscode/extensions"],
    ),
    (
        "com.vscodium.codium",
        "VSCodium (Flatpak)",
        &["~/.var/app/com.vscodium.codium/config/VSCodium"],
        &["~/.var/app/com.vscodium.codium/data/codium/extensions", "~/.vscode-oss/extensions"],
    ),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub name: String,
    pub cmd: Vec<String>,
    pub config: PathBuf,
    pub ext: PathBuf,
    pub flatpak: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Product {
    pub name_short: String,
    pub name_long: String,
    pub data_folder: String,
}

/// Locate the editor's product.json from its launcher (follows symlinks and wrapper scripts).
pub fn find_product_json(binary: &Path, known_roots: &[&str]) -> Option<Product> {
    let real = std::fs::canonicalize(binary).unwrap_or_else(|_| binary.to_path_buf());
    let mut candidates: Vec<PathBuf> = real.ancestors().skip(1).take(4).map(Path::to_path_buf).collect();
    // wrapper scripts (Arch and others) mention the real install folder
    if let Ok(bytes) = std::fs::read(&real) {
        let head = &bytes[..bytes.len().min(8192)];
        if !head.contains(&0) {
            let s = String::from_utf8_lossy(head);
            for m in find_install_paths(&s) {
                let p = PathBuf::from(&m);
                candidates.extend(p.ancestors().take(4).map(Path::to_path_buf));
            }
        }
    }
    candidates.extend(known_roots.iter().map(PathBuf::from));
    let skip = ["/", "/usr", "/opt", "/usr/lib", "/usr/share", "/usr/bin"];
    let mut seen = std::collections::HashSet::new();
    for base in candidates {
        if skip.contains(&base.to_string_lossy().as_ref()) || !seen.insert(base.clone()) {
            continue;
        }
        for rel in ["resources/app/product.json", "product.json"] {
            let Ok(text) = std::fs::read_to_string(base.join(rel)) else { continue };
            let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
            let get = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            if !get("nameShort").is_empty() && !get("dataFolderName").is_empty() {
                return Some(Product {
                    name_short: get("nameShort"),
                    name_long: get("nameLong"),
                    data_folder: get("dataFolderName"),
                });
            }
        }
    }
    None
}

/// Paths like /usr/..., /opt/..., /snap/... mentioned in a script.
fn find_install_paths(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    for start in ["/usr/", "/opt/", "/snap/"] {
        let mut from = 0;
        while let Some(i) = s[from..].find(start) {
            let i = from + i;
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b"._/+-".contains(&b[j])) {
                j += 1;
            }
            out.push(s[i..j].to_string());
            from = j;
        }
    }
    out
}

fn first_existing(paths: &[&str]) -> PathBuf {
    let v: Vec<PathBuf> = paths.iter().map(|p| expand(p)).collect();
    v.iter().find(|p| p.exists()).cloned().unwrap_or_else(|| v[0].clone())
}

fn flatpak_installed(app_id: &str) -> bool {
    Path::new("/var/lib/flatpak/app").join(app_id).is_dir()
        || home().join(".local/share/flatpak/app").join(app_id).is_dir()
}

static CACHE: Mutex<Option<(Instant, PathBuf, Vec<Variant>)>> = Mutex::new(None);

pub fn clear_cache() {
    *CACHE.lock().unwrap() = None;
}

/// All VS Code-like editors on this computer, with their real settings/extensions folders.
pub fn installed() -> Vec<Variant> {
    if let Some((t, h, v)) = CACHE.lock().unwrap().as_ref() {
        if t.elapsed().as_secs() < 30 && *h == home() {
            return v.clone();
        }
    }
    let mut found: Vec<Variant> = Vec::new();
    for (cmd, name, cfg_name, data_folder, roots) in COMMANDS {
        let Some(binary) = which(cmd) else { continue };
        let (mut name, mut cfg_name, mut data_folder) =
            (name.to_string(), cfg_name.to_string(), data_folder.to_string());
        if let Some(p) = find_product_json(&binary, roots) {
            name = match p.name_short.as_str() {
                "Code" => "VS Code".into(),
                "Code - OSS" => "Code - OSS".into(),
                "Code - Insiders" => "VS Code Insiders".into(),
                _ if !p.name_long.is_empty() => p.name_long.clone(),
                _ => p.name_short.clone(),
            };
            cfg_name = p.name_short;
            data_folder = p.data_folder;
        } else if *cmd == "code" && config_home().join("Code - OSS").exists() && !config_home().join("Code").exists() {
            (name, cfg_name, data_folder) = ("Code - OSS".into(), "Code - OSS".into(), ".vscode-oss".into());
        }
        let config = config_home().join(&cfg_name);
        if found.iter().any(|v| v.config == config) {
            continue; // e.g. both `codium` and `vscodium` commands
        }
        found.push(Variant {
            name,
            cmd: vec![binary.display().to_string()],
            config,
            ext: home().join(&data_folder).join("extensions"),
            flatpak: false,
        });
    }
    if which("flatpak").is_some() {
        for (app_id, name, cfgs, exts) in FLATPAKS {
            if flatpak_installed(app_id) {
                found.push(Variant {
                    name: name.to_string(),
                    cmd: vec!["flatpak".into(), "run".into(), app_id.to_string()],
                    config: first_existing(cfgs),
                    ext: first_existing(exts),
                    flatpak: true,
                });
            }
        }
    }
    *CACHE.lock().unwrap() = Some((Instant::now(), home(), found.clone()));
    found
}

pub fn detect(settings: &Settings) -> Option<Variant> {
    let found = installed();
    found.iter().find(|v| v.name == settings.vscode).cloned().or_else(|| found.into_iter().next())
}

pub fn available() -> Vec<String> {
    installed().into_iter().map(|v| v.name).collect()
}

pub fn settings_file(v: &Variant) -> PathBuf {
    v.config.join("User").join("settings.json")
}

pub fn instance_dir(profile: &Profile) -> PathBuf {
    paths::conf_dir().join("vscode").join(&profile.id)
}

/// A copy of an environmentVariables list with CLAUDE_CONFIG_DIR set (or removed if None).
fn env_list_with(current: Option<&Value>, config_dir: Option<&Path>) -> Vec<Value> {
    let mut items: Vec<Value> = current
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|x| x.is_object() && x.get("name").and_then(Value::as_str) != Some("CLAUDE_CONFIG_DIR"))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if let Some(d) = config_dir {
        items.push(json!({"name": "CLAUDE_CONFIG_DIR", "value": d.display().to_string()}));
    }
    items
}

fn profile_target(profile: &Profile) -> Option<PathBuf> {
    (!profile.cli_dir.is_empty()).then(|| expand(&profile.cli_dir))
}

pub enum Current {
    Profile(String),
    /// A folder set by hand that no profile uses.
    Other(String),
    /// settings.json couldn't be read.
    Unreadable,
}

/// Which profile your main VS Code's Claude extension uses.
pub fn current_profile(v: &Variant, cfg: &Config) -> Current {
    let data = match std::fs::read_to_string(settings_file(v)) {
        Ok(t) => match jsonc::parse(&t) {
            Ok(d) => d,
            Err(_) => return Current::Unreadable,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(_) => return Current::Unreadable,
    };
    let mut raw = String::new();
    for x in data.get(ENV_SETTING).and_then(Value::as_array).into_iter().flatten() {
        if x.get("name").and_then(Value::as_str) == Some("CLAUDE_CONFIG_DIR") {
            raw = match x.get("value") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Null) | None => String::new(),
                Some(other) => other.to_string(),
            };
        }
    }
    let target = expand(if raw.is_empty() { paths::DEFAULT_CLI_DIR } else { &raw });
    for p in &cfg.profiles {
        if p.use_cli && p.cli_path() == target {
            return Current::Profile(p.id.clone());
        }
    }
    Current::Other(raw)
}

/// Point your main VS Code's Claude extension at this profile's account.
pub fn switch(v: &Variant, profile: &Profile) -> Result<(), String> {
    let path = settings_file(v);
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let exists = path.exists();
    let text = if exists { std::fs::read_to_string(&path).map_err(|e| e.to_string())? } else { "{\n}\n".into() };
    // If the file is broken we don't touch it.
    let data = jsonc::parse(&text)
        .map_err(|e| format!("Your VS Code settings.json has an error, so it was left alone. ({e})"))?;
    let backup = path.with_file_name("settings.json.before-pfc-linux");
    if exists && !backup.exists() {
        std::fs::copy(&path, &backup).map_err(|e| e.to_string())?;
    }
    let list = env_list_with(data.get(ENV_SETTING), profile_target(profile).as_deref());
    let value = (!list.is_empty()).then(|| Value::Array(list));
    let new_text = jsonc::set(&text, ENV_SETTING, value.as_ref())?;
    jsonc::parse(&new_text).map_err(|e| format!("Internal error editing settings.json: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &new_text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    paths::log(&format!("vscode: main {} now uses profile {}", v.name, profile.id));
    Ok(())
}

fn lighten(hex: &str, amount: f64) -> String {
    let h = hex.trim_start_matches('#');
    let c = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128) as f64;
    let l = |x: f64| (x + (255.0 - x) * amount) as u8;
    format!("#{:02x}{:02x}{:02x}", l(c(0)), l(c(2)), l(c(4)))
}

/// Create/refresh the separate VS Code instance folder for a profile.
pub fn prepare_instance(v: &Variant, profile: &Profile, settings: &Settings) -> Result<PathBuf, String> {
    let inst = instance_dir(profile);
    let user = inst.join("User");
    std::fs::create_dir_all(&user).map_err(|e| e.to_string())?;
    let main_user = v.config.join("User");
    let mut data = match std::fs::read_to_string(main_user.join("settings.json")) {
        Ok(t) => jsonc::parse(&t).unwrap_or_else(|e| {
            paths::log(&format!("vscode: couldn't read main settings ({e}); starting from empty settings"));
            Map::new()
        }),
        Err(_) => Map::new(),
    };
    let list = env_list_with(data.get(ENV_SETTING), profile_target(profile).as_deref());
    if list.is_empty() {
        data.remove(ENV_SETTING);
    } else {
        data.insert(ENV_SETTING.into(), Value::Array(list));
    }
    // Your main VS Code keeps the shared extensions up to date; this window doesn't race it.
    // Only autoCheckUpdates is set: newer VS Code rewrites `"extensions.autoUpdate": false` to "off" by
    // itself, and that rewrite left the file with unsaved changes the next time the window opened.
    data.remove("extensions.autoUpdate");
    data.insert("extensions.autoCheckUpdates".into(), json!(false));
    let prefix = format!("[{}] ", profile.name);
    let title = data
        .get("window.title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("${dirty}${activeEditorShort}${separator}${rootName}${separator}${appName}")
        .replace(&prefix, "");
    data.insert("window.title".into(), json!(format!("{prefix}{title}")));
    if settings.vscode_color_titlebar {
        let mut colors =
            data.get("workbench.colorCustomizations").and_then(Value::as_object).cloned().unwrap_or_default();
        colors.insert("titleBar.activeBackground".into(), json!(profile.color));
        colors.insert("titleBar.activeForeground".into(), json!("#ffffff"));
        colors.insert("titleBar.inactiveBackground".into(), json!(lighten(&profile.color, 0.35)));
        colors.insert("titleBar.inactiveForeground".into(), json!("#ffffff"));
        data.insert("workbench.colorCustomizations".into(), Value::Object(colors));
        data.entry("window.titleBarStyle").or_insert(json!("custom"));
    }
    let header = "// Made by PFC from your main VS Code settings each time this window opens.\n\
                  // Change settings in your main VS Code instead; edits here are replaced next time.\n";
    let body = {
        let mut buf = Vec::new();
        let mut ser =
            serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(b"    "));
        serde::Serialize::serialize(&Value::Object(data), &mut ser).map_err(|e| e.to_string())?;
        String::from_utf8(buf).unwrap()
    };
    let text = format!("{header}{body}\n");
    let file = user.join("settings.json");
    // Leave the file alone while this profile's window is open (VS Code owns it then) and when nothing
    // changed, so VS Code never finds it edited behind its back.
    if pids(profile).is_empty() {
        if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&file, &text).map_err(|e| e.to_string())?;
        }
        drop_settings_backups(&inst, &file);
    }
    for name in SHARED {
        let (src, dst) = (main_user.join(name), user.join(name));
        if !src.exists() {
            continue;
        }
        if let Ok(meta) = std::fs::symlink_metadata(&dst) {
            if !meta.file_type().is_symlink() {
                continue; // something real is there; leave it alone
            }
            if std::fs::read_link(&dst).ok().as_deref() == Some(src.as_path()) {
                continue;
            }
            let _ = std::fs::remove_file(&dst);
        }
        let _ = std::os::unix::fs::symlink(&src, &dst);
    }
    Ok(inst)
}

/// Remove VS Code's saved unsaved-changes copies of this instance's settings.json. They are only
/// ever left by VS Code editing the generated file itself, and restoring one makes VS Code refuse to
/// write settings ("the file has unsaved changes") until you save it by hand.
fn drop_settings_backups(inst: &Path, settings_file: &Path) {
    let want = format!("vscode-userdata:{}", settings_file.display());
    let Ok(dirs) = std::fs::read_dir(inst.join("Backups")) else { return };
    for dir in dirs.flatten() {
        let Ok(files) = std::fs::read_dir(dir.path().join("vscode-userdata")) else { continue };
        for f in files.flatten() {
            let path = f.path();
            let Ok(mut fh) = std::fs::File::open(&path) else { continue };
            let mut head = vec![0u8; want.len() + 1];
            let read = std::io::Read::read_exact(&mut fh, &mut head).is_ok();
            if read && head.starts_with(want.as_bytes()) && matches!(head[want.len()], b' ' | b'\n') {
                let _ = std::fs::remove_file(&path);
                paths::log(&format!("vscode: removed a stale unsaved copy of {}", settings_file.display()));
            }
        }
    }
}

fn vscode_env(profile: &Profile, settings: &Settings) -> Env {
    let mut env = if profile.use_cli { profile_env(profile, settings, None) } else { process::current_env() };
    // If started from inside a VS Code terminal, these would make `code` reuse that window.
    env.retain(|k, _| {
        let k = k.to_string_lossy();
        !(k.starts_with("VSCODE_IPC_HOOK")
            || [
                "VSCODE_PID",
                "VSCODE_CWD",
                "ELECTRON_RUN_AS_NODE",
                "VSCODE_NLS_CONFIG",
                "VSCODE_HANDLES_UNCAUGHT_ERRORS",
            ]
            .contains(&k.as_ref()))
    });
    env
}

/// Open (or focus) this profile's separate VS Code window.
pub fn launch(profile: &Profile, settings: &Settings, open: &[String]) -> Result<(), String> {
    let v = detect(settings).ok_or("VS Code isn't installed (couldn't find the code command).")?;
    let env = vscode_env(profile, settings);
    let inst = prepare_instance(&v, profile, settings)?;
    let mut argv = v.cmd.clone();
    if v.flatpak {
        if let Some(d) = env.get(std::ffi::OsStr::new("CLAUDE_CONFIG_DIR")) {
            argv.insert(2, format!("--env=CLAUDE_CONFIG_DIR={}", d.to_string_lossy())); // flatpak run --env=... app
        }
    }
    argv.push(format!("--user-data-dir={}", inst.display()));
    argv.push(format!("--extensions-dir={}", v.ext.display()));
    argv.extend(open.iter().map(|p| paths::absolute(&expand(p)).display().to_string()));
    paths::log(&format!("vscode: {}", argv.join(" ")));
    process::spawn_detached(&argv, Some(&env), None).map(|_| ()).map_err(|e| format!("Couldn't start VS Code: {e}"))
}

pub fn pids(profile: &Profile) -> Vec<u32> {
    let flag = format!("--user-data-dir={}", instance_dir(profile).display());
    process::cmdlines()
        .into_iter()
        .filter(|(_, a)| process::has_arg(a, &flag) && !process::has_arg_prefix(a, "--type="))
        .map(|(p, _)| p)
        .collect()
}

pub fn command_path(profile: &Profile) -> PathBuf {
    paths::bin_dir().join(profile.vscode_command_name())
}

pub fn write_command(profile: &Profile) -> Result<(), String> {
    let path = command_path(profile);
    if path.exists() && !is_managed(&path) {
        return Err(format!("{} already exists and wasn't made by PFC, so it was left alone.", tilde(&path)));
    }
    std::fs::create_dir_all(paths::bin_dir()).map_err(|e| e.to_string())?;
    let me = quote::sh_join(&crate::desktop::self_command());
    let text = format!(
        "#!/bin/sh\n{}\n# Opens VS Code with the \"{}\" Claude profile. Change it in PFC.\nexec {me} --open-vscode {} \"$@\"\n",
        paths::MANAGED_MARK,
        profile.name,
        quote::sh(&profile.id)
    );
    crate::integrations::write_executable(&path, &text)
}

pub fn remove_command(profile: &Profile) {
    let path = command_path(profile);
    if path.exists() && is_managed(&path) {
        let _ = std::fs::remove_file(path);
    }
}
