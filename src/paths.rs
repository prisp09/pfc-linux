// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! Folder locations and small path helpers. Everything is read from the environment on each
//! call (not cached), so tests can point HOME and XDG_* at a throwaway folder.

use std::env;
use std::path::{Path, PathBuf};

pub const APP_ID: &str = "pfc-linux";
pub const APP_NAME: &str = "PFC - Linux";
/// The name of 2.0.0 test builds and older versions, whose files are moved or cleaned up.
pub const OLD_ID: &str = "claude-profiles";
pub const OLD_MANAGED_MARK: &str = "# claude-profiles:managed";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const URL_HANDLER_DESKTOP: &str = "pfc-linux-url.desktop";
pub const MANAGED_MARK: &str = "# pfc-linux:managed";
pub const OLD_URL_HANDLER_DESKTOP: &str = "claude-profiles-url.desktop";
pub const DEFAULT_CLI_DIR: &str = "~/.claude";
pub const CLI_INSTALL_CMD: &str = "curl -fsSL https://claude.ai/install.sh | bash";
pub const DESKTOP_DOCS_URL: &str = "https://code.claude.com/docs/en/desktop-linux";

pub fn home() -> PathBuf {
    env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn xdg(var: &str, fallback: &[&str]) -> PathBuf {
    match env::var_os(var).filter(|v| !v.is_empty()) {
        Some(v) => PathBuf::from(v),
        None => fallback.iter().fold(home(), |p, part| p.join(part)),
    }
}

pub fn config_home() -> PathBuf {
    xdg("XDG_CONFIG_HOME", &[".config"])
}
pub fn data_home() -> PathBuf {
    xdg("XDG_DATA_HOME", &[".local", "share"])
}
pub fn cache_home() -> PathBuf {
    xdg("XDG_CACHE_HOME", &[".cache"])
}
pub fn conf_dir() -> PathBuf {
    config_home().join(APP_ID)
}
pub fn conf_file() -> PathBuf {
    conf_dir().join("profiles.json")
}
pub fn pending_file() -> PathBuf {
    conf_dir().join("pending-signin.json")
}
pub fn cache_dir() -> PathBuf {
    cache_home().join(APP_ID)
}
pub fn apps_dir() -> PathBuf {
    data_home().join("applications")
}
pub fn bin_dir() -> PathBuf {
    home().join(".local").join("bin")
}
pub fn log_file() -> PathBuf {
    cache_dir().join("pfc-linux.log")
}

/// Default Claude Desktop data folder, shown with ~ (respects XDG_CONFIG_HOME).
pub fn default_desktop_dir() -> String {
    tilde(&config_home().join("Claude"))
}

/// Expand a leading ~ and $VARS / ${VARS}.
pub fn expand(p: &str) -> PathBuf {
    let p = expand_vars(p);
    if p == "~" {
        return home();
    }
    if let Some(rest) = p.strip_prefix("~/") {
        return home().join(rest);
    }
    PathBuf::from(p)
}

fn expand_vars(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() {
            let (name, next) = if chars[i + 1] == '{' {
                match chars[i + 2..].iter().position(|&c| c == '}') {
                    Some(end) => (chars[i + 2..i + 2 + end].iter().collect::<String>(), i + 3 + end),
                    None => (String::new(), i),
                }
            } else {
                let n: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == '_').collect();
                let len = n.len();
                (n, i + 1 + len)
            };
            if !name.is_empty() {
                if let Ok(v) = env::var(&name) {
                    out.push_str(&v);
                    i = next;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Show a path with ~ instead of the home folder.
pub fn tilde(p: &Path) -> String {
    let h = home();
    if p == h {
        return "~".into();
    }
    match p.strip_prefix(&h) {
        Ok(rest) if h != Path::new("/") => format!("~/{}", rest.display()),
        _ => p.display().to_string(),
    }
}

pub fn tilde_str(p: &str) -> String {
    tilde(Path::new(p))
}

/// Find an executable on PATH (or check a path that contains a slash).
pub fn which(cmd: &str) -> Option<PathBuf> {
    if cmd.is_empty() {
        return None;
    }
    if cmd.contains('/') {
        let p = PathBuf::from(cmd);
        return is_executable(&p).then_some(p);
    }
    let path = env::var_os("PATH")?;
    env::split_paths(&path).map(|d| d.join(cmd)).find(|p| is_executable(p))
}

pub fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

pub fn bin_on_path() -> bool {
    let bin = bin_dir();
    env::var_os("PATH").map(|p| env::split_paths(&p).any(|d| d == bin)).unwrap_or(false)
}

/// Absolute version of a path without resolving symlinks.
pub fn absolute(p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf())
    }
}

/// Append a line to the app's log. Never fails.
pub fn log(msg: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(cache_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_file()) {
        let _ = writeln!(f, "{} {}", timestamp(), msg);
    }
}

fn timestamp() -> String {
    // Local time via `date` would need a process; use UTC seconds, readable enough for a log.
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = (secs / 86400, secs % 86400);
    let (y, m, d) = civil_from_days(days as i64);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

pub fn now_secs() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// A short random hex string (for temp script names).
pub fn random_hex() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.write_u32(std::process::id());
    format!("{:010x}", h.finish() & 0xff_ffff_ffff)
}
