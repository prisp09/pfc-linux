// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! Claude Desktop instances (one Electron --user-data-dir per profile) and claude:// link routing.

use crate::claude::{find_desktop, profile_env};
use crate::config::{Config, Profile, Settings};
use crate::paths::{self, expand, which};
use crate::process;
use crate::quote;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Seconds a "waiting for sign-in" marker stays valid.
pub const PENDING_MAX_AGE: f64 = 15.0 * 60.0;

/// How to call this program from a .desktop file or script.
pub fn self_command() -> Vec<String> {
    let candidates = [
        which(paths::APP_ID),
        Some(paths::bin_dir().join(paths::APP_ID)),
        Some(PathBuf::from("/usr/local/bin").join(paths::APP_ID)),
        Some(PathBuf::from("/usr/bin").join(paths::APP_ID)),
    ];
    for c in candidates.into_iter().flatten() {
        if paths::is_executable(&c) {
            return vec![c.display().to_string()];
        }
    }
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| paths::APP_ID.into());
    vec![exe]
}

fn is_helper(args: &[String]) -> bool {
    process::has_arg_prefix(args, "--type=")
}

/// Is this the Claude Desktop (Electron) main process? Excludes Claude Code CLI processes.
pub fn looks_like_desktop(args: &[String]) -> bool {
    let exe = process::program(args);
    if crate::kde::is_copy(exe) {
        return true;
    }
    let low = exe.to_lowercase();
    if low.contains("claude-code") || low.contains("/.local/share/claude/") || low.ends_with("/.local/bin/claude") {
        return false;
    }
    let base = Path::new(&low).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    if base == "claude-desktop" || base == "claude-desktop-unofficial" {
        return true;
    }
    // Inside Claude Desktop's own folder, only the app itself: not its crash reporter, VM helper or
    // the wrapper it runs Claude Code sessions in (those belong to whichever profile started them).
    if low.contains("/claude-desktop/") || exe.starts_with("/opt/Claude/") {
        return base == "claude" || base.starts_with("electron");
    }
    // electron started with the app bundle as an argument
    base.starts_with("electron")
        && args.iter().skip(1).take(3).any(|a| a.ends_with("app.asar") && a.to_lowercase().contains("claude"))
}

/// Main (non-helper) processes of this profile's Claude Desktop.
pub fn desktop_pids(profile: &Profile) -> Vec<u32> {
    let me = std::process::id();
    let flag = (!profile.desktop_dir.is_empty())
        .then(|| format!("--user-data-dir={}", expand(&profile.desktop_dir).display()));
    process::cmdlines()
        .into_iter()
        .filter(|(pid, args)| {
            if *pid == me || is_helper(args) {
                return false;
            }
            match &flag {
                Some(f) => process::has_arg(args, f),
                None => {
                    let exe = process::program(args);
                    // our own program copy for this profile, or Claude Desktop itself
                    let mine = !crate::kde::is_copy(exe)
                        || Path::new(exe).file_name().is_some_and(|n| *n == *crate::kde::program_name(&profile.id));
                    !process::has_arg_prefix(args, "--user-data-dir") && mine && looks_like_desktop(args)
                }
            }
        })
        .map(|(pid, _)| pid)
        .collect()
}

pub fn launch_desktop(profile: &Profile, settings: &Settings, url: Option<&str>) -> Result<(), String> {
    let mut argv =
        find_desktop(settings).ok_or("Claude Desktop isn't installed (couldn't find the claude-desktop command).")?;
    if crate::kde::active(settings) {
        match crate::kde::program_for(profile, &argv) {
            Ok(own) => argv = own,
            Err(e) => paths::log(&format!("kde: no separate taskbar entry for {}: {e}", profile.id)),
        }
    }
    if !profile.desktop_dir.is_empty() {
        let d = expand(&profile.desktop_dir);
        std::fs::create_dir_all(&d).map_err(|e| format!("Couldn't create {}: {e}", d.display()))?;
        argv.push(format!("--user-data-dir={}", d.display()));
    }
    if let Some(u) = url {
        argv.push(u.to_string());
    }
    let env = (profile.link_code_tab && profile.use_cli).then(|| profile_env(profile, settings, None));
    let _ = std::fs::create_dir_all(paths::cache_dir());
    let logf = paths::cache_dir().join(format!("desktop-{}.log", profile.id));
    // Never log a sign-in code.
    let shown: Vec<String> = argv
        .iter()
        .map(|a| if a.starts_with("claude://") { a.split('?').next().unwrap_or("").to_string() } else { a.clone() })
        .collect();
    paths::log(&format!("desktop: {}", shown.join(" ")));
    process::spawn_detached(&argv, env.as_ref(), Some(&logf))
        .map(|_| ())
        .map_err(|e| format!("Couldn't start Claude Desktop: {e}"))
}

pub fn quit_desktop(profile: &Profile) -> usize {
    desktop_pids(profile).into_iter().filter(|p| process::terminate(*p)).count()
}

// Sign-in links (claude://...) are opened by whichever app is registered for them, which is
// always the default Claude window. We register a tiny router instead: if a profile has just
// started signing in, the link goes to that profile's window; otherwise to normal Claude.

pub fn set_pending_signin(profile: &Profile) {
    let _ = std::fs::create_dir_all(paths::conf_dir());
    let _ =
        std::fs::write(paths::pending_file(), json!({"profile": profile.id, "time": paths::now_secs()}).to_string());
}

pub fn read_pending() -> Option<String> {
    let text = std::fs::read_to_string(paths::pending_file()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let t = v.get("time")?.as_f64()?;
    if paths::now_secs() - t <= PENDING_MAX_AGE { v.get("profile")?.as_str().map(String::from) } else { None }
}

pub fn clear_pending() {
    let _ = std::fs::remove_file(paths::pending_file());
}

fn xdg_mime(args: &[&str]) -> Option<String> {
    which("xdg-mime")?;
    let mut argv = vec!["xdg-mime".to_string()];
    argv.extend(args.iter().map(|s| s.to_string()));
    process::run(&argv, None, Duration::from_secs(10)).ok().map(|o| o.stdout.trim().to_string())
}

pub fn xdg_default_handler() -> String {
    xdg_mime(&["query", "default", "x-scheme-handler/claude"]).unwrap_or_default()
}

/// Make our router the handler for claude:// links. Remembers the previous handler.
pub fn ensure_url_handler(cfg: &mut Config) -> bool {
    if !cfg.settings.route_signin || which("xdg-mime").is_none() {
        return false;
    }
    write_url_handler_desktop();
    let current = xdg_default_handler();
    let ours = current == paths::URL_HANDLER_DESKTOP || current == paths::OLD_URL_HANDLER_DESKTOP;
    if !current.is_empty() && !ours && current != cfg.settings.prev_url_handler {
        cfg.settings.prev_url_handler = current.clone();
        let _ = cfg.save();
    }
    if xdg_mime(&["default", paths::URL_HANDLER_DESKTOP, "x-scheme-handler/claude"]).is_none() {
        return false;
    }
    if current != paths::URL_HANDLER_DESKTOP {
        paths::log(&format!(
            "url handler registered (previous: {})",
            if current.is_empty() { "none" } else { &current }
        ));
    }
    true
}

/// Claude Desktop's own .desktop file for claude:// links, if one is installed.
pub fn other_claude_handler() -> String {
    let mut dirs = vec![paths::apps_dir()];
    let data_dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty());
    for d in data_dirs.as_deref().unwrap_or("/usr/local/share:/usr/share").split(':').filter(|d| !d.is_empty()) {
        dirs.push(Path::new(d).join("applications"));
    }
    for d in dirs {
        let mut files: Vec<_> = std::fs::read_dir(&d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
            .collect();
        files.sort();
        for f in files {
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            if name == paths::URL_HANDLER_DESKTOP || name == paths::OLD_URL_HANDLER_DESKTOP {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&f) {
                if text.contains("x-scheme-handler/claude")
                    && !text.contains(paths::MANAGED_MARK)
                    && !text.contains(paths::OLD_MANAGED_MARK)
                {
                    return name;
                }
            }
        }
    }
    String::new()
}

pub fn restore_url_handler(cfg: &Config) {
    if which("xdg-mime").is_none() || xdg_default_handler() != paths::URL_HANDLER_DESKTOP {
        return;
    }
    let prev = if cfg.settings.prev_url_handler.is_empty() {
        other_claude_handler()
    } else {
        cfg.settings.prev_url_handler.clone()
    };
    if !prev.is_empty() && prev != paths::URL_HANDLER_DESKTOP {
        xdg_mime(&["default", &prev, "x-scheme-handler/claude"]);
        paths::log(&format!("url handler handed back to {prev}"));
    }
}

pub fn write_url_handler_desktop() {
    let target = paths::apps_dir().join(paths::URL_HANDLER_DESKTOP);
    let system = Path::new("/usr/share/applications").join(paths::URL_HANDLER_DESKTOP);
    if system.exists() && !target.exists() {
        return; // installed system-wide by a package
    }
    let _ = std::fs::create_dir_all(paths::apps_dir());
    let mut cmd = self_command();
    cmd.push("--handle-url".into());
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=PFC link router\nExec={} %u\nNoDisplay=true\nTerminal=false\nMimeType=x-scheme-handler/claude;\n{}\n",
        quote::desktop_exec(&cmd),
        paths::MANAGED_MARK
    );
    let _ = std::fs::write(target, text);
    update_desktop_db();
}

pub fn update_desktop_db() {
    if which("update-desktop-database").is_some() {
        let _ = process::run(
            &["update-desktop-database".into(), paths::apps_dir().display().to_string()],
            None,
            Duration::from_secs(15),
        );
    }
}

/// Called by the desktop for a claude:// link: send it to the profile that's signing in.
pub fn handle_url(url: &str) -> Result<(), String> {
    let cfg = Config::load();
    let pending = read_pending();
    let profile = match pending.as_deref().and_then(|id| cfg.get(id)) {
        Some(p) => {
            clear_pending();
            p.clone()
        }
        None => cfg.profiles.iter().find(|p| p.desktop_dir.is_empty()).cloned().unwrap_or_else(|| {
            let mut p = Profile::new("Default", true, None);
            p.id = "default".into();
            p.use_cli = false;
            p
        }),
    };
    let shown: String = url.split('?').next().unwrap_or("").chars().take(80).collect();
    paths::log(&format!("link routed to profile '{}': {shown}", profile.id));
    launch_desktop(&profile, &cfg.settings, Some(url))
}

// ---- window icons on X11 -------------------------------------------------------------------
//
// Claude Desktop names every window "com.anthropic.Claude", whatever profile it belongs to, so a
// taskbar can't tell the profiles apart by that. On X11 a window also carries its own picture
// (_NET_WM_ICON), which many taskbars show (Xfce, MATE, LXQt, Openbox and tint2, ...): we set it to
// the profile's colored icon. Wayland has no equivalent for one app to set on another's window.

const ICON_MARK: &str = "_PFC_ICON";

fn icon_cardinals(img: &image::RgbaImage) -> Vec<u32> {
    let mut data = Vec::new();
    for size in [128u32, 64, 32] {
        let small = image::imageops::resize(img, size, size, image::imageops::FilterType::Lanczos3);
        data.extend([size, size]);
        data.extend(small.pixels().map(|p| {
            let [r, g, b, a] = p.0;
            u32::from_be_bytes([a, r, g, b])
        }));
    }
    data
}

/// Give the profiles' open Claude Desktop windows on X11 their profile's icon. Returns how many
/// windows belong to these profiles (whether or not they needed it).
pub fn color_windows(profiles: &[Profile]) -> usize {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, PropMode};
    use x11rb::wrapper::ConnectionExt as _;

    if std::env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) {
        return 0;
    }
    let wanted: Vec<(&Profile, Vec<u32>)> = profiles
        .iter()
        .filter(|p| p.use_desktop)
        .map(|p| (p, desktop_pids(p)))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    if wanted.is_empty() {
        return 0;
    }
    let Ok((conn, screen)) = x11rb::connect(None) else { return 0 };
    let root = conn.setup().roots[screen].root;
    let atom = |name: &str| conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok().map(|r| r.atom);
    let (Some(list), Some(pid_atom), Some(icon_atom), Some(mark)) =
        (atom("_NET_CLIENT_LIST"), atom("_NET_WM_PID"), atom("_NET_WM_ICON"), atom(ICON_MARK))
    else {
        return 0;
    };
    let prop = |win: u32, a: u32, ty: AtomEnum| conn.get_property(false, win, a, ty, 0, 1 << 16).ok()?.reply().ok();
    let windows: Vec<u32> =
        prop(root, list, AtomEnum::WINDOW).and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default();
    let mut found = 0;
    for (p, pids) in wanted {
        let Some(rgb) = crate::icons::parse_color(&p.color) else { continue };
        let label = format!("{}:{:02x}{:02x}{:02x}", p.id, rgb[0], rgb[1], rgb[2]);
        let mut data: Option<Vec<u32>> = None;
        for &win in &windows {
            let pid = prop(win, pid_atom, AtomEnum::CARDINAL).and_then(|r| r.value32().and_then(|mut v| v.next()));
            if !pid.is_some_and(|pid| pids.contains(&pid)) {
                continue;
            }
            found += 1;
            if prop(win, mark, AtomEnum::STRING).is_some_and(|r| r.value == label.as_bytes()) {
                continue;
            }
            if data.is_none() {
                data = crate::icons::profile_pixels(p).map(|img| icon_cardinals(&img));
            }
            let Some(d) = &data else { break };
            let _ = conn.change_property32(PropMode::REPLACE, win, icon_atom, AtomEnum::CARDINAL, d);
            let _ = conn.change_property8(PropMode::REPLACE, win, mark, AtomEnum::STRING, label.as_bytes());
        }
    }
    let _ = conn.flush();
    found
}

/// `color_windows` on a background thread, at most one at a time.
pub fn color_windows_soon(profiles: Vec<Profile>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static BUSY: AtomicBool = AtomicBool::new(false);
    if profiles.is_empty() || std::env::var_os("DISPLAY").is_none() || BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        color_windows(&profiles);
        BUSY.store(false, Ordering::SeqCst);
    });
}

/// After launching a profile's Claude Desktop from the command line (or the app menu), wait for its
/// windows on X11 and give them the profile's icon.
pub fn color_windows_after_launch(profile: &Profile) {
    if std::env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) {
        return;
    }
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(700));
        if color_windows(std::slice::from_ref(profile)) > 0 {
            // Claude opens its main window a moment after the first one.
            std::thread::sleep(Duration::from_secs(3));
            color_windows(std::slice::from_ref(profile));
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_the_app_counts_as_claude_desktop() {
        assert!(looks_like_desktop(&v(&["/usr/lib/claude-desktop/claude-desktop"])));
        assert!(looks_like_desktop(&v(&["/usr/lib/claude-desktop/claude-desktop --user-data-dir=/x"])));
        assert!(looks_like_desktop(&v(&["/usr/bin/claude-desktop", "claude://x"])));
        for helper in [
            "/usr/lib/claude-desktop/chrome_crashpad_handler --database=/h/.config/Claude-work/Crashpad",
            "/usr/lib/claude-desktop/resources/disclaimer --pgroup -- /h/.config/Claude/claude-code/2/claude",
            "/usr/lib/claude-desktop/resources/cowork-linux-helper -socket /run/x.sock",
            "/home/me/.local/bin/claude",
        ] {
            assert!(!looks_like_desktop(&v(&[helper])), "{helper}");
        }
    }
}
