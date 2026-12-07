// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! The PFC window (egui).

use crate::claude::{self, SignIn, Status};
use crate::config::{COLORS, Config, Profile, slugify};
use crate::desktop;
use crate::integrations::{self, menu_entry_path, menu_label};
use crate::paths::{self, APP_NAME, VERSION, config_home, expand, tilde, which};
use crate::process;
use crate::terminal;
use crate::vscode::{self, Current, Variant};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Layout, Margin, RichText, Sense, Stroke, TextStyle, Ui,
    Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

// ---- colors -----------------------------------------------------------------------------

/// The app's colors. Light is the original look; dark keeps the same warm tones.
struct Palette {
    bg: Color32,
    card: Color32,
    border: Color32,
    border_hover: Color32,
    box_edge: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    accent_dark: Color32,
    sel: Color32,
    button: Color32,
    button_hover: Color32,
    ok: Color32,
    warn: Color32,
    bad: Color32,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

static LIGHT: Palette = Palette {
    bg: rgb(0xf6f5f1),
    card: Color32::WHITE,
    border: rgb(0xe2dfd5),
    border_hover: rgb(0xcfcabe),
    box_edge: rgb(0xb3aea2),
    text: rgb(0x1f1e1b),
    muted: rgb(0x6c6a62),
    accent: rgb(0xc96442),
    accent_dark: rgb(0xa9502f),
    sel: rgb(0xece8dd),
    button: rgb(0xf1efe8),
    button_hover: rgb(0xe7e3d8),
    ok: rgb(0x2f7d4f),
    warn: rgb(0xa86400),
    bad: rgb(0xb3261e),
};

static DARK: Palette = Palette {
    bg: rgb(0x1c1b19),
    card: rgb(0x262522),
    border: rgb(0x393732),
    border_hover: rgb(0x4d4a43),
    box_edge: rgb(0x6a665d),
    text: rgb(0xedebe5),
    muted: rgb(0xa3a096),
    accent: rgb(0xc96442),
    accent_dark: rgb(0xb25536),
    sel: rgb(0x33312c),
    button: rgb(0x302e2a),
    button_hover: rgb(0x3b3934),
    ok: rgb(0x6cc08f),
    warn: rgb(0xe2a64a),
    bad: rgb(0xec7468),
};

static DARK_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn pal() -> &'static Palette {
    if DARK_ON.load(std::sync::atomic::Ordering::Relaxed) { &DARK } else { &LIGHT }
}

fn hex(c: &str) -> Color32 {
    Color32::from_hex(c).unwrap_or(LIGHT.accent)
}

// ---- background work -----------------------------------------------------------------------

/// What's installed. Found in the background because looking for Claude Code may ask the
/// login shell, which can take a few seconds.
#[derive(Clone, Default)]
struct Detected {
    desktop: Option<Vec<String>>,
    vscode: Option<Variant>,
    vscodes: Vec<String>,
    terminals: Vec<String>,
    auto_terminal: Option<String>,
    auto_cli: Option<String>,
    auto_desktop: Option<Vec<String>>,
    auto_vscode: Option<String>,
}

fn detect(cfg: &Config) -> Detected {
    let s = &cfg.settings;
    let mut auto = s.clone();
    auto.claude_cli.clear();
    auto.desktop_cmd.clear();
    auto.terminal.clear();
    auto.vscode.clear();
    vscode::clear_cache();
    Detected {
        desktop: claude::find_desktop(s),
        vscode: vscode::detect(s),
        vscodes: vscode::available(),
        terminals: terminal::available_terminals(),
        auto_terminal: terminal::detect_terminal(&auto).map(|t| t.name()),
        auto_cli: claude::find_cli(&auto),
        auto_desktop: claude::find_desktop(&auto),
        auto_vscode: vscode::detect(&auto).map(|v| v.name),
    }
}

enum Msg {
    Status(String, Status),
    Detected(Box<Detected>),
    Folder(FolderTarget, PathBuf),
}

#[derive(Clone, Copy, PartialEq)]
enum FolderTarget {
    EditCli,
    EditDesktop,
    EditWorkdir,
    VsOpen,
}

#[derive(Clone)]
enum Timer {
    Reassert,
    RefreshRunning,
}

// ---- dialogs ---------------------------------------------------------------------------------

struct EditState {
    creating: bool,
    id: String,
    name: String,
    color: String,
    use_cli: bool,
    cli_dir: String,
    use_desk: bool,
    desk_dir: String,
    workdir: String,
    cmd: String,
    mkcmd: bool,
    use_vs: bool,
    vscmd: String,
    mkvscmd: bool,
    touched_cli: bool,
    touched_desk: bool,
    touched_cmd: bool,
    touched_vscmd: bool,
    error: String,
    focus_name: bool,
}

impl EditState {
    fn new(p: Option<&Profile>, cfg: &Config) -> EditState {
        let creating = p.is_none();
        let p = p.cloned().unwrap_or_else(|| {
            // a name (and so folders and commands) no profile uses yet
            let taken = |n: &str| cfg.profiles.iter().any(|p| p.id == slugify(n) || p.name == n);
            let name = ["Work", "Client", "Side project", "Team"]
                .iter()
                .map(|s| s.to_string())
                .chain((2..).map(|i| format!("Profile {i}")))
                .find(|n| !taken(n))
                .unwrap_or_default();
            let mut p = Profile::new(&name, false, Some(&cfg.next_color()));
            p.id = String::new();
            p
        });
        EditState {
            creating,
            id: p.id.clone(),
            name: p.name.clone(),
            color: p.color.clone(),
            use_cli: p.use_cli,
            cli_dir: p.cli_dir.clone(),
            use_desk: p.use_desktop,
            desk_dir: p.desktop_dir.clone(),
            workdir: if p.workdir.is_empty() { "~".into() } else { p.workdir.clone() },
            cmd: p.command_name(),
            mkcmd: creating || p.shell_command,
            use_vs: p.use_vscode,
            vscmd: if p.vscode_command.is_empty() {
                format!("code-{}", if p.id.is_empty() { "work" } else { &p.id })
            } else {
                p.vscode_command.clone()
            },
            mkvscmd: creating || p.vscode_shell_command,
            touched_cli: !creating,
            touched_desk: !creating,
            touched_cmd: !creating,
            touched_vscmd: !creating,
            error: String::new(),
            focus_name: true,
        }
    }

    /// While creating, folders and commands follow the name until edited by hand.
    fn follow_name(&mut self) {
        if !self.creating {
            return;
        }
        let slug = slugify(&self.name);
        if !self.touched_cli {
            self.cli_dir = format!("~/.claude-{slug}");
        }
        if !self.touched_desk {
            self.desk_dir = tilde(&config_home().join(format!("Claude-{slug}")));
        }
        if !self.touched_cmd {
            self.cmd = format!("claude-{slug}");
        }
        if !self.touched_vscmd {
            self.vscmd = format!("code-{slug}");
        }
    }
}

struct SettingsState {
    cli: String,
    desk: String,
    term: String,
    custom: String,
    noupd: bool,
    route: bool,
    vscode: String,
    tbar: bool,
    taskbar: bool,
    theme: String,
}

#[derive(Clone)]
enum Confirm {
    SignOut(String),
    VsSwitch(String),
}

enum Dialog {
    None,
    Edit(Box<EditState>),
    Settings(Box<SettingsState>),
    Delete { id: String, wipe: bool },
    Confirm { title: String, text: String, ok: String, action: Confirm },
    Info { title: String, text: String, error: bool },
}

// ---- the app -------------------------------------------------------------------------------

pub struct App {
    cfg: Config,
    selected: String,
    status: HashMap<String, Status>,
    pending: HashSet<String>,
    det: Option<Detected>,
    detecting: bool,
    running_desktop: HashSet<String>,
    running_vscode: HashSet<String>,
    vscode_current: Option<Current>,
    last_poll: Instant,
    timers: Vec<(Instant, Timer)>,
    watching: HashMap<String, (SignIn, String, u32, Instant)>,
    dialog: Dialog,
    flash: Option<(String, Color32, Instant)>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    ctx: egui::Context,
    focused: bool,
    last_focus_refresh: Instant,
    /// For docs and checks: PFC_SCREENSHOT=out.png saves the window and quits.
    screenshot: Option<(PathBuf, u32)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, select: Option<String>) -> App {
        setup_style(&cc.egui_ctx);
        let (tx, rx) = channel();
        let mut cfg = Config::load();
        let selected = select
            .filter(|s| cfg.get(s).is_some())
            .or_else(|| cfg.profiles.first().map(|p| p.id.clone()))
            .unwrap_or_default();
        if cfg.settings.route_signin {
            desktop::ensure_url_handler(&mut cfg);
        }
        // Bring existing menu entries and commands up to date (after an upgrade, say).
        if !cfg.first_run {
            let before = serde_json::to_string(&cfg.profiles).ok();
            integrations::refresh(&mut cfg);
            if serde_json::to_string(&cfg.profiles).ok() != before {
                let _ = cfg.save();
            }
        }
        let first_run = cfg.first_run;
        let extra = cfg.profiles.len().saturating_sub(1);
        let mut app = App {
            cfg,
            selected,
            status: HashMap::new(),
            pending: HashSet::new(),
            det: None,
            detecting: false,
            running_desktop: HashSet::new(),
            running_vscode: HashSet::new(),
            vscode_current: None,
            last_poll: Instant::now(),
            timers: Vec::new(),
            watching: HashMap::new(),
            dialog: Dialog::None,
            flash: None,
            tx,
            rx,
            ctx: cc.egui_ctx.clone(),
            focused: true,
            last_focus_refresh: Instant::now(),
            screenshot: std::env::var_os("PFC_SCREENSHOT").map(|p| (PathBuf::from(p), 0)),
        };
        match std::env::var("PFC_SCREENSHOT_DIALOG").as_deref() {
            Ok("new") => app.run_act(Act::New),
            Ok("settings") => app.run_act(Act::Settings),
            _ => {}
        }
        app.refresh(false);
        if first_run && app.screenshot.is_none() {
            app.flash_msg(
                &(String::from("Welcome! Your normal Claude setup is the Personal profile.")
                    + &if extra > 0 {
                        format!(" Found {extra} existing profile(s) and added them.")
                    } else {
                        " Click “New profile” to add a work account.".into()
                    }),
                pal().muted,
            );
        }
        app
    }

    fn flash_msg(&mut self, msg: &str, color: Color32) {
        self.flash = Some((msg.into(), color, Instant::now()));
    }

    fn ok(&mut self, msg: &str) {
        self.flash_msg(msg, pal().ok);
    }

    fn error(&mut self, msg: &str) {
        paths::log(&format!("error: {msg}"));
        self.dialog = Dialog::Info { title: APP_NAME.into(), text: msg.into(), error: true };
    }

    fn info(&mut self, text: &str) {
        self.dialog = Dialog::Info { title: APP_NAME.into(), text: text.into(), error: false };
    }

    /// Show a failure, or the success message.
    fn report(&mut self, r: Result<(), String>, ok_msg: &str) -> bool {
        match r {
            Ok(()) => {
                if !ok_msg.is_empty() {
                    self.ok(ok_msg);
                }
                true
            }
            Err(e) => {
                self.error(&e);
                false
            }
        }
    }

    fn save(&mut self) {
        if let Err(e) = self.cfg.save() {
            self.error(&format!("Couldn't save your profiles: {e}"));
        }
    }

    fn profile(&self, id: &str) -> Option<Profile> {
        self.cfg.get(id).cloned()
    }

    // ---- background ------------------------------------------------------------------------

    fn check_status(&mut self, p: &Profile, force: bool) {
        if !p.use_cli || self.pending.contains(&p.id) || (!force && self.status.contains_key(&p.id)) {
            return;
        }
        self.pending.insert(p.id.clone());
        let (tx, ctx, p, settings) = (self.tx.clone(), self.ctx.clone(), p.clone(), self.cfg.settings.clone());
        std::thread::spawn(move || {
            let s = claude::cli_status(&p, &settings);
            let _ = tx.send(Msg::Status(p.id, s));
            ctx.request_repaint();
        });
    }

    fn redetect(&mut self) {
        if self.detecting {
            return;
        }
        self.detecting = true;
        let (tx, ctx, cfg) = (self.tx.clone(), self.ctx.clone(), self.cfg.clone());
        std::thread::spawn(move || {
            let d = detect(&cfg);
            let _ = tx.send(Msg::Detected(Box::new(d)));
            ctx.request_repaint();
        });
    }

    fn refresh(&mut self, force: bool) {
        for p in self.cfg.profiles.clone() {
            if force {
                self.status.remove(&p.id);
            }
            self.check_status(&p, force);
        }
        self.redetect();
        self.poll_running();
        if force {
            self.flash_msg("Refreshed.", pal().muted);
        }
    }

    fn poll_running(&mut self) {
        self.last_poll = Instant::now();
        self.running_desktop = self
            .cfg
            .profiles
            .iter()
            .filter(|p| p.use_desktop && !desktop::desktop_pids(p).is_empty())
            .map(|p| p.id.clone())
            .collect();
        desktop::color_windows_soon(
            self.cfg.profiles.iter().filter(|p| self.running_desktop.contains(&p.id)).cloned().collect(),
        );
        self.running_vscode =
            self.cfg.profiles.iter().filter(|p| !vscode::pids(p).is_empty()).map(|p| p.id.clone()).collect();
        self.vscode_current =
            self.det.as_ref().and_then(|d| d.vscode.as_ref()).map(|v| vscode::current_profile(v, &self.cfg));
    }

    fn after(&mut self, secs: f64, t: Timer) {
        self.timers.push((Instant::now() + Duration::from_secs_f64(secs), t));
    }

    /// Claude Desktop may register itself for claude:// links when it starts; take them back
    /// for the next few seconds so the sign-in reaches the right window.
    fn reassert_handler(&mut self) {
        for s in [3.0, 8.0, 15.0] {
            self.after(s, Timer::Reassert);
        }
    }

    /// After a sign-in/out, re-check this profile every few seconds until it changes.
    fn watch_status(&mut self, id: &str) {
        let before = self.status.get(id).cloned().unwrap_or_default();
        self.watching.insert(id.into(), (before.state, before.email, 0, Instant::now() + Duration::from_secs(4)));
    }

    fn tick(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Status(id, s) => {
                    self.pending.remove(&id);
                    self.status.insert(id, s);
                }
                Msg::Detected(d) => {
                    self.det = Some(*d);
                    self.detecting = false;
                    self.poll_running();
                }
                Msg::Folder(target, path) => self.folder_picked(target, path),
            }
        }
        let now = Instant::now();
        let due: Vec<Timer> = self.timers.iter().filter(|(t, _)| *t <= now).map(|(_, x)| x.clone()).collect();
        self.timers.retain(|(t, _)| *t > now);
        for t in due {
            match t {
                Timer::Reassert => {
                    desktop::ensure_url_handler(&mut self.cfg);
                }
                Timer::RefreshRunning => self.poll_running(),
            }
        }
        if now.duration_since(self.last_poll) > Duration::from_secs(4) {
            self.poll_running();
        }
        // sign-in watchers
        let ids: Vec<String> = self.watching.keys().cloned().collect();
        for id in ids {
            let Some(p) = self.profile(&id) else {
                self.watching.remove(&id);
                continue;
            };
            let (bs, be, n, next) = self.watching[&id].clone();
            if now < next {
                continue;
            }
            let cur = self.status.get(&id).cloned().unwrap_or_default();
            if n > 0
                && !self.pending.contains(&id)
                && (cur.state.clone(), cur.email.clone()) != (bs.clone(), be.clone())
            {
                self.watching.remove(&id);
                let what = if cur.state == SignIn::In {
                    format!("signed in as {}", if cur.email.is_empty() { "your account" } else { &cur.email })
                } else {
                    "signed out".into()
                };
                self.ok(&format!("{}: {what}", p.name));
                continue;
            }
            if n >= 60 {
                self.watching.remove(&id);
                continue;
            }
            if !self.pending.contains(&id) {
                self.check_status(&p, true);
            }
            self.watching.insert(id, (bs, be, n + 1, now + Duration::from_secs(4)));
        }
        // Coming back to the window (e.g. after signing in somewhere else): refresh quietly.
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        if focused && !self.focused && self.last_focus_refresh.elapsed() > Duration::from_secs(10) {
            self.last_focus_refresh = Instant::now();
            for p in self.cfg.profiles.clone() {
                self.check_status(&p, true);
            }
            self.poll_running();
        }
        self.focused = focused;
        // wake up for the next timer, watcher, or poll
        let mut next = Duration::from_secs(4);
        for (t, _) in &self.timers {
            next = next.min(t.saturating_duration_since(now));
        }
        for (_, _, _, t) in self.watching.values() {
            next = next.min(t.saturating_duration_since(now));
        }
        if let Some((_, _, t)) = &self.flash {
            next = next.min((*t + Duration::from_secs(8)).saturating_duration_since(now));
        }
        ctx.request_repaint_after(next.max(Duration::from_millis(50)));
    }

    fn pick_folder(&self, target: FolderTarget, start: PathBuf, title: &str) {
        let (tx, ctx, title) = (self.tx.clone(), self.ctx.clone(), title.to_string());
        std::thread::spawn(move || {
            if let Some(p) = rfd::FileDialog::new().set_directory(start).set_title(title).pick_folder() {
                let _ = tx.send(Msg::Folder(target, p));
                ctx.request_repaint();
            }
        });
    }

    fn folder_picked(&mut self, target: FolderTarget, path: PathBuf) {
        if target == FolderTarget::VsOpen {
            if let Some(p) = self.profile(&self.selected) {
                let r = vscode::launch(&p, &self.cfg.settings, &[path.display().to_string()]);
                self.report(r, &format!("Opening {} in VS Code for {}...", tilde(&path), p.name));
            }
            return;
        }
        if let Dialog::Edit(e) = &mut self.dialog {
            let t = tilde(&path);
            match target {
                FolderTarget::EditCli => {
                    e.cli_dir = t;
                    e.touched_cli = true;
                }
                FolderTarget::EditDesktop => {
                    e.desk_dir = t;
                    e.touched_desk = true;
                }
                FolderTarget::EditWorkdir => e.workdir = t,
                FolderTarget::VsOpen => {}
            }
        }
    }

    // ---- actions ---------------------------------------------------------------------------

    fn toggle(&mut self, id: &str, f: impl FnOnce(&mut Profile)) {
        if let Some(p) = self.cfg.get_mut(id) {
            f(p);
        }
        self.save();
        integrations::refresh(&mut self.cfg);
        self.refresh(false);
    }

    fn copy_env(&mut self, p: &Profile) {
        let sh = claude::user_shell();
        self.ctx.copy_text(claude::shell_exports(p, &self.cfg.settings, sh).join("\n"));
        let who =
            if sh == claude::Shell::Posix { "bash/zsh".to_string() } else { format!("your {} shell", sh.label()) };
        self.ok(&format!("Copied for {who}. Paste it into a terminal to make that terminal use this profile."));
    }

    fn set_shell_cmd(&mut self, id: &str, on: bool) {
        let Some(p) = self.profile(id) else { return };
        if on {
            match integrations::write_shell_command(&p, &self.cfg.settings) {
                Ok(()) => {
                    self.cfg.get_mut(id).unwrap().shell_command = true;
                    let mut msg = format!("Created {}.", p.command_name());
                    if !paths::bin_on_path() {
                        msg += &format!(" Log out and back in so {} is on your PATH.", tilde(&paths::bin_dir()));
                    }
                    self.ok(&msg);
                }
                Err(e) => self.error(&e),
            }
        } else {
            integrations::remove_shell_command(&p);
            self.cfg.get_mut(id).unwrap().shell_command = false;
            self.ok(&format!("Removed {}.", p.command_name()));
        }
        self.save();
    }

    fn set_vscode_cmd(&mut self, id: &str, on: bool) {
        let Some(p) = self.profile(id) else { return };
        if on {
            let name = p.vscode_command_name();
            if let Some(problem) = integrations::validate_command_name(&name, &p.id, &self.cfg, Some(&p.command_name()))
            {
                self.error(&format!("{problem}\n\nRename it with Edit."));
                return;
            }
            match vscode::write_command(&p) {
                Ok(()) => {
                    self.cfg.get_mut(id).unwrap().vscode_shell_command = true;
                    self.ok(&format!("Created {name}. Try: {name} ~/your-project"));
                }
                Err(e) => self.error(&e),
            }
        } else {
            vscode::remove_command(&p);
            self.cfg.get_mut(id).unwrap().vscode_shell_command = false;
            self.ok("Removed the VS Code command.");
        }
        self.save();
    }

    fn set_menu(&mut self, id: &str, on: bool) {
        let Some(p) = self.profile(id) else { return };
        if on {
            match integrations::write_menu_entry(&p, &self.cfg.settings) {
                Ok(()) => {
                    self.cfg.get_mut(id).unwrap().menu_entry = true;
                    self.ok("Added to your app menu. It may take a few seconds to show up.");
                }
                Err(e) => self.error(&e),
            }
        } else {
            integrations::remove_menu_entry(&p);
            self.cfg.get_mut(id).unwrap().menu_entry = false;
            self.ok("Removed from your app menu.");
        }
        self.save();
    }

    fn open_desktop(&mut self, p: &Profile) {
        let first_time = !p.desktop_dir.is_empty() && !p.desktop_path().exists();
        if first_time && self.cfg.settings.route_signin {
            desktop::set_pending_signin(p);
            desktop::ensure_url_handler(&mut self.cfg);
            self.reassert_handler();
        }
        let r = desktop::launch_desktop(p, &self.cfg.settings, None);
        if self.report(r, &format!("Opening Claude Desktop for {}...", p.name)) {
            self.after(2.5, Timer::RefreshRunning);
        }
    }

    fn desktop_signin(&mut self, p: &Profile) {
        if self.cfg.settings.route_signin && which("xdg-mime").is_some() {
            desktop::set_pending_signin(p);
            desktop::ensure_url_handler(&mut self.cfg);
            self.reassert_handler();
            let r = desktop::launch_desktop(p, &self.cfg.settings, None);
            if self.report(r, "") {
                self.info(&format!(
                    "A Claude window for “{}” is opening.\n\nSign in there. When your browser sends you back to Claude, \
                     the login goes to this profile's window (for the next 15 minutes).\n\nIf the browser picks the wrong \
                     account, sign out on claude.ai in the browser or use a private window.",
                    p.name
                ));
                self.after(2.5, Timer::RefreshRunning);
            }
        } else {
            let others: Vec<String> = self
                .cfg
                .profiles
                .iter()
                .filter(|o| o.id != p.id && o.use_desktop && self.running_desktop.contains(&o.id))
                .map(|o| o.name.clone())
                .collect();
            let mut note = String::from("Sign-in link routing is off in Settings.");
            if !others.is_empty() {
                note += &format!(
                    "\n\nClose the other Claude windows first ({}), otherwise the sign-in may land in one of them.",
                    others.join(", ")
                );
            }
            let r = desktop::launch_desktop(p, &self.cfg.settings, None);
            if self.report(r, "") {
                self.info(&note);
            }
        }
    }

    fn close_desktop(&mut self, p: &Profile) {
        let n = desktop::quit_desktop(p);
        if n > 0 {
            self.ok(&format!("Closed Claude Desktop for {}.", p.name));
        } else {
            self.flash_msg("That window wasn't open.", pal().muted);
        }
        self.after(1.5, Timer::RefreshRunning);
    }

    fn run_confirm(&mut self, action: Confirm) {
        match action {
            Confirm::SignOut(id) => {
                if let Some(p) = self.profile(&id) {
                    let r = terminal::cli_signout(&p, &self.cfg.settings);
                    if self.report(r, "Signing out...") {
                        self.watch_status(&id);
                    }
                }
            }
            Confirm::VsSwitch(id) => {
                let (Some(p), Some(v)) = (self.profile(&id), self.det.as_ref().and_then(|d| d.vscode.clone())) else {
                    return;
                };
                if self.report(vscode::switch(&v, &p), &format!("Main {} switched to {}.", v.name, p.name)) {
                    self.poll_running();
                    self.info(&format!(
                        "Done. Your main {} now uses “{}”.\n\nReload any open VS Code windows so the Claude extension \
                         picks it up: Ctrl+Shift+P, then “Developer: Reload Window”.",
                        v.name, p.name
                    ));
                }
            }
        }
    }

    fn delete_profile(&mut self, id: &str, wipe: bool) {
        let Some(p) = self.profile(id) else { return };
        if wipe {
            // Only processes with this profile's own data folder; never the normal Claude window.
            if !p.desktop_dir.is_empty() {
                desktop::quit_desktop(&p);
                std::thread::sleep(Duration::from_millis(500));
            }
            let protected = [expand(paths::DEFAULT_CLI_DIR), expand(&paths::default_desktop_dir()), paths::home()];
            for f in delete_folders(&p) {
                let d = expand(&f);
                // Never touch the default folders, even if someone typed them in.
                if d.exists() && !protected.contains(&d) {
                    let _ = std::fs::remove_dir_all(&d);
                }
            }
        }
        integrations::remove_shell_command(&p);
        vscode::remove_command(&p);
        integrations::remove_menu_entry(&p);
        self.cfg.profiles.retain(|x| x.id != id);
        self.save();
        self.status.remove(id);
        self.selected = self.cfg.profiles.first().map(|p| p.id.clone()).unwrap_or_default();
        self.ok(&format!("Deleted {}.", p.name));
    }

    fn save_edit(&mut self, e: &mut EditState) -> bool {
        let name = e.name.trim().to_string();
        if name.is_empty() {
            e.error = "Give the profile a name.".into();
            return false;
        }
        if !e.use_cli && !e.use_desk {
            e.error = "Pick Claude Code, Claude Desktop, or both.".into();
            return false;
        }
        let cli_dir = e.cli_dir.trim().to_string();
        let desk_dir = e.desk_dir.trim().to_string();
        let default_desk = paths::default_desktop_dir();
        for (label, val, is_cli, default) in [
            ("Claude Code", &cli_dir, true, paths::DEFAULT_CLI_DIR),
            ("Claude Desktop", &desk_dir, false, default_desk.as_str()),
        ] {
            if !(if is_cli { e.use_cli } else { e.use_desk }) {
                continue;
            }
            let mine = expand(if val.is_empty() { default } else { val });
            for other in &self.cfg.profiles {
                if other.id == e.id || !(if is_cli { other.use_cli } else { other.use_desktop }) {
                    continue;
                }
                let theirs = if is_cli { &other.cli_dir } else { &other.desktop_dir };
                if expand(if theirs.is_empty() { default } else { theirs }) == mine {
                    e.error = format!("“{}” already uses that {label} folder. Each profile needs its own.", other.name);
                    return false;
                }
            }
        }
        let new_cmd = e.cmd.trim().to_string();
        let new_vscmd = e.vscmd.trim().to_string();
        let use_vs = e.use_cli && e.use_vs;
        if e.use_cli {
            if let Some(problem) =
                integrations::validate_command_name(&new_cmd, &e.id, &self.cfg, use_vs.then_some(new_vscmd.as_str()))
            {
                e.error = problem;
                return false;
            }
        }
        if use_vs {
            if let Some(problem) = integrations::validate_command_name(&new_vscmd, &e.id, &self.cfg, None) {
                e.error = format!("VS Code command: {problem}");
                return false;
            }
        }
        let id = if e.creating {
            let id = self.cfg.unique_id(&slugify(&name));
            let mut p = Profile::new(&name, false, None);
            p.id = id.clone();
            self.cfg.profiles.push(p);
            id
        } else {
            let old = self.profile(&e.id).unwrap();
            if old.command_name() != new_cmd {
                integrations::remove_shell_command(&old); // renaming: drop the old command
            }
            if old.vscode_command_name() != new_vscmd {
                vscode::remove_command(&old);
            }
            e.id.clone()
        };
        {
            let p = self.cfg.get_mut(&id).unwrap();
            p.name = name.clone();
            p.color = e.color.clone();
            p.use_cli = e.use_cli;
            p.cli_dir = cli_dir.clone();
            p.use_desktop = e.use_desk;
            p.desktop_dir = desk_dir;
            p.workdir = if e.workdir.trim().is_empty() { "~".into() } else { e.workdir.trim().into() };
            p.command = if new_cmd.is_empty() { format!("claude-{id}") } else { new_cmd };
            p.use_vscode = use_vs;
            p.vscode_command = if new_vscmd.is_empty() { format!("code-{id}") } else { new_vscmd };
        }
        let p = self.profile(&id).unwrap();
        if p.use_cli && !cli_dir.is_empty() {
            let _ = std::fs::create_dir_all(expand(&cli_dir));
        }
        let mut warnings = Vec::new();
        if p.use_cli && e.mkcmd {
            let r = integrations::write_shell_command(&p, &self.cfg.settings);
            self.cfg.get_mut(&id).unwrap().shell_command = r.is_ok();
            if let Err(w) = r {
                warnings.push(w);
            }
        } else if p.shell_command {
            integrations::remove_shell_command(&p);
            self.cfg.get_mut(&id).unwrap().shell_command = false;
        }
        if use_vs && e.mkvscmd {
            let r = vscode::write_command(&p);
            self.cfg.get_mut(&id).unwrap().vscode_shell_command = r.is_ok();
            if let Err(w) = r {
                warnings.push(w);
            }
        } else if p.vscode_shell_command {
            vscode::remove_command(&p);
            self.cfg.get_mut(&id).unwrap().vscode_shell_command = false;
        }
        self.save();
        integrations::refresh(&mut self.cfg);
        self.selected = id.clone();
        self.status.remove(&id);
        let p = self.profile(&id).unwrap();
        self.check_status(&p, true);
        self.poll_running();
        self.ok(&format!("{} {name}.", if e.creating { "Created" } else { "Saved" }));
        if !warnings.is_empty() {
            self.error(&warnings.join("\n\n"));
        }
        true
    }

    fn save_settings(&mut self, s: &SettingsState) {
        let st = &mut self.cfg.settings;
        st.claude_cli = s.cli.trim().into();
        st.desktop_cmd = s.desk.trim().into();
        st.terminal = if s.term == "Automatic" { String::new() } else { s.term.clone() };
        st.terminal_custom = s.custom.trim().into();
        st.disable_cli_autoupdate = s.noupd;
        st.vscode = if s.vscode == "Automatic" { String::new() } else { s.vscode.clone() };
        st.vscode_color_titlebar = s.tbar;
        st.separate_taskbar = s.taskbar;
        st.theme = s.theme.clone();
        let was = st.route_signin;
        st.route_signin = s.route;
        self.save();
        if self.cfg.settings.route_signin {
            desktop::ensure_url_handler(&mut self.cfg);
        } else if was {
            desktop::restore_url_handler(&self.cfg);
        }
        integrations::refresh(&mut self.cfg);
        claude::clear_shell_cache();
        self.refresh(true);
        self.ok("Settings saved.");
    }
}

fn delete_folders(p: &Profile) -> Vec<String> {
    let mut v: Vec<String> =
        [&p.cli_dir, &p.desktop_dir].iter().filter(|x| !x.is_empty()).map(|x| x.to_string()).collect();
    if vscode::instance_dir(p).exists() {
        v.push(tilde(&vscode::instance_dir(p)));
    }
    v
}

// ---- style -------------------------------------------------------------------------------

/// Use the desktop's own UI font when fontconfig can tell us which one it is.
fn system_font(pattern: &str) -> Option<Vec<u8>> {
    let out =
        process::run(&["fc-match".into(), "-f".into(), "%{file}".into(), pattern.into()], None, Duration::from_secs(3))
            .ok()?;
    let f = out.stdout.trim();
    let low = f.to_lowercase();
    if low.ends_with(".ttf") || low.ends_with(".otf") { std::fs::read(f).ok() } else { None }
}

fn setup_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Some(regular) = system_font("sans-serif") {
        fonts.font_data.insert("system".into(), egui::FontData::from_owned(regular).into());
        fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "system".into());
    }
    let bold = FontFamily::Name("bold".into());
    let mut bold_list = fonts.families[&FontFamily::Proportional].clone();
    if let Some(b) = system_font("sans-serif:bold") {
        fonts.font_data.insert("system-bold".into(), egui::FontData::from_owned(b).into());
        bold_list.insert(0, "system-bold".into());
    }
    fonts.families.insert(bold, bold_list);
    ctx.set_fonts(fonts);

    ctx.style_mut(|s| {
        use TextStyle::*;
        s.text_styles = [
            (Heading, FontId::new(22.0, FontFamily::Name("bold".into()))),
            (Body, FontId::new(14.0, FontFamily::Proportional)),
            (Button, FontId::new(14.0, FontFamily::Proportional)),
            (Small, FontId::new(12.0, FontFamily::Proportional)),
            (Monospace, FontId::new(13.0, FontFamily::Monospace)),
        ]
        .into();
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.scroll = egui::style::ScrollStyle::solid();
    });
    apply_theme(ctx, false);
}

/// Whether the dark colors should be used: the Theme setting, or the desktop's own preference.
fn wants_dark(ctx: &egui::Context, setting: &str) -> bool {
    let setting = std::env::var("PFC_THEME").unwrap_or_else(|_| setting.to_string());
    match setting.as_str() {
        "dark" => true,
        "system" => ctx.system_theme() == Some(egui::Theme::Dark),
        _ => false,
    }
}

fn apply_theme(ctx: &egui::Context, dark: bool) {
    DARK_ON.store(dark, std::sync::atomic::Ordering::Relaxed);
    ctx.style_mut(|s| {
        let v = &mut s.visuals;
        *v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = pal().bg;
        v.window_fill = pal().bg;
        v.extreme_bg_color = pal().card;
        v.faint_bg_color = pal().sel;
        v.override_text_color = Some(pal().text);
        v.hyperlink_color = pal().accent_dark;
        v.selection.bg_fill = pal().accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0_f32, pal().accent);
        v.window_corner_radius = CornerRadius::same(10);
        v.window_stroke = Stroke::new(1.0_f32, pal().border);
        let w = &mut v.widgets;
        for (st, fill) in
            [(&mut w.inactive, pal().button), (&mut w.hovered, pal().button_hover), (&mut w.active, pal().button_hover)]
        {
            st.weak_bg_fill = fill;
            st.bg_fill = fill;
            st.corner_radius = CornerRadius::same(6);
            st.bg_stroke = Stroke::new(1.0_f32, pal().border);
            st.fg_stroke = Stroke::new(1.0_f32, pal().text);
        }
        w.hovered.bg_stroke = Stroke::new(1.0_f32, pal().border_hover);
        w.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal().border);
        w.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal().text);
        w.noninteractive.corner_radius = CornerRadius::same(6);
        w.open.weak_bg_fill = pal().sel;
    });
}

// ---- small widgets -----------------------------------------------------------------------

fn dot(ui: &mut Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, color);
}

/// A checkbox drawn here rather than with egui's own, which comes out round and faint with this
/// theme. Clicking the box or its text toggles it.
fn checkbox(ui: &mut Ui, on: &mut bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    const BOX: f32 = 16.0;
    const GAP: f32 = 7.0;
    let galley = text.into().into_galley(
        ui,
        Some(egui::TextWrapMode::Wrap),
        (ui.available_width() - BOX - GAP).max(40.0),
        egui::TextStyle::Body,
    );
    let size = Vec2::new(BOX + GAP + galley.size().x, galley.size().y.max(BOX));
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let enabled = ui.is_enabled();
    if ui.is_rect_visible(rect) {
        let b = egui::Rect::from_center_size(egui::pos2(rect.left() + BOX / 2.0, rect.center().y), Vec2::splat(BOX));
        let dim = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
        let p = ui.painter();
        if *on {
            p.rect_filled(b, 3.0, dim(if resp.hovered() { pal().accent_dark } else { pal().accent }));
            let pt = |x: f32, y: f32| egui::pos2(b.left() + x * BOX, b.top() + y * BOX);
            p.add(egui::Shape::line(
                vec![pt(0.24, 0.52), pt(0.43, 0.70), pt(0.77, 0.32)],
                Stroke::new(2.0_f32, Color32::WHITE),
            ));
        } else {
            let edge = if resp.hovered() { pal().muted } else { pal().box_edge };
            p.rect(b, 3.0, pal().card, Stroke::new(1.5_f32, dim(edge)), egui::StrokeKind::Inside);
        }
        if resp.has_focus() {
            p.rect_stroke(b.expand(2.0), 4.0, Stroke::new(1.5_f32, pal().accent), egui::StrokeKind::Outside);
        }
        let pos = egui::pos2(b.right() + GAP, rect.center().y - galley.size().y / 2.0);
        p.galley(pos, galley.clone(), dim(pal().text));
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *on, galley.text()));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn accent_button(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let b = egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(if enabled {
        pal().accent
    } else {
        pal().accent.gamma_multiply(0.45)
    });
    ui.add_enabled(enabled, b).clicked()
}

fn button(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Button::new(text)).clicked()
}

fn small_button(ui: &mut Ui, text: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(text).small())).clicked()
}

fn muted(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).small().color(pal().muted)).wrap());
}

fn para(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(text).wrap());
}

fn bold(text: impl Into<String>) -> RichText {
    RichText::new(text).family(FontFamily::Name("bold".into()))
}

fn card(ui: &mut Ui, title: &str, subtitle: &str, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(pal().card)
        .stroke(Stroke::new(1.0_f32, pal().border))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(bold(title).size(16.0));
                if !subtitle.is_empty() {
                    ui.label(RichText::new(subtitle).small().color(pal().muted));
                }
            });
            ui.add_space(4.0);
            body(ui);
        });
    ui.add_space(12.0);
}

fn status_line(ui: &mut Ui, color: Color32, words: &str, value: Option<&str>, detail: Option<&str>) {
    ui.horizontal_wrapped(|ui| {
        dot(ui, color, 9.0);
        ui.label(words);
        if let Some(v) = value {
            ui.label(bold(v));
        }
        if let Some(d) = detail {
            ui.label(RichText::new(d).small().color(pal().muted));
        }
    });
}

fn info_row(ui: &mut Ui, label: &str, value: &str) -> bool {
    let mut clicked = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(label).small().color(pal().muted));
        ui.label(RichText::new(value).monospace());
    });
    let _ = &mut clicked;
    clicked
}

fn info_row_open(ui: &mut Ui, label: &str, value: &str) -> bool {
    let mut clicked = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(label).small().color(pal().muted));
        ui.label(RichText::new(value).monospace());
        clicked = small_button(ui, "Open");
    });
    clicked
}

// ---- drawing -------------------------------------------------------------------------------

/// UI events collected while drawing, run afterwards (so drawing only borrows the app).
enum Act {
    Select(String),
    New,
    Edit(String),
    Delete(String),
    Settings,
    Refresh,
    Toggle(String, &'static str),
    InstallCli,
    OpenCode(String),
    OpenShell(String),
    CopyEnv(String),
    SignIn(String),
    SignOut(String),
    ShellCmd(String, bool),
    OpenFolder(PathBuf),
    LinkCodeTab(String, bool),
    OpenDesktop(String),
    CloseDesktop(String),
    DesktopSignIn(String),
    DesktopDocs,
    VsOpen(String),
    VsOpenFolder(String),
    VsSwitch(String),
    VsCmd(String, bool),
    Menu(String, bool),
}

impl App {
    fn subtitle(&self, p: &Profile) -> (String, Color32) {
        if !p.use_cli {
            return ("Claude Desktop only".into(), pal().muted);
        }
        match self.status.get(&p.id).map(|s| (&s.state, &s.email)) {
            None => ("Checking...".into(), pal().muted),
            Some((SignIn::In, e)) => (if e.is_empty() { "Signed in".into() } else { e.clone() }, pal().ok),
            Some((SignIn::Out, _)) => ("Not signed in".into(), pal().warn),
            Some((SignIn::NoCli, _)) => ("Claude Code not installed".into(), pal().muted),
            Some(_) => ("Couldn't check".into(), pal().bad),
        }
    }

    fn draw_list(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        for p in &self.cfg.profiles {
            let sel = p.id == self.selected;
            let resp = egui::Frame::new()
                .fill(if sel { pal().sel } else { pal().card })
                .corner_radius(6)
                .inner_margin(Margin { left: 10, right: 8, top: 7, bottom: 7 })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.add_space(4.0);
                            dot(ui, hex(&p.color), 12.0);
                        });
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(bold(&p.name)).wrap().selectable(false));
                            if p.is_default_setup() {
                                ui.add(
                                    egui::Label::new(RichText::new("Your normal setup").small().color(pal().muted))
                                        .selectable(false),
                                );
                            }
                            let (sub, color) = self.subtitle(p);
                            ui.add(egui::Label::new(RichText::new(sub).small().color(color)).wrap().selectable(false));
                            let mut open = Vec::new();
                            if self.running_desktop.contains(&p.id) {
                                open.push("Claude Desktop");
                            }
                            if self.running_vscode.contains(&p.id) {
                                open.push("VS Code");
                            }
                            if !open.is_empty() {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    dot(ui, pal().ok, 7.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("{} open", open.join(" + ")))
                                                .small()
                                                .color(pal().muted),
                                        )
                                        .selectable(false),
                                    );
                                });
                            }
                        });
                    });
                })
                .response;
            if sel {
                let r = resp.rect;
                ui.painter().rect_filled(egui::Rect::from_min_size(r.min, Vec2::new(3.0, r.height())), 2, pal().accent);
            }
            let resp = ui.interact(resp.rect, ui.id().with(("row", &p.id)), Sense::click());
            if resp.clicked() {
                acts.push(Act::Select(p.id.clone()));
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            ui.add_space(2.0);
        }
    }

    fn draw_detail(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let Some(p) = self.cfg.get(&self.selected) else {
            ui.add_space(20.0);
            muted(ui, "Create a profile to get started.");
            return;
        };
        let id = p.id.clone();
        let det = self.det.clone().unwrap_or_default();
        let loading = self.det.is_none();

        // header
        ui.horizontal_wrapped(|ui| {
            dot(ui, hex(&p.color), 18.0);
            ui.heading(&p.name);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, "Delete", true) {
                    acts.push(Act::Delete(id.clone()));
                }
                if button(ui, "Edit", true) {
                    acts.push(Act::Edit(id.clone()));
                }
            });
        });
        ui.add_space(10.0);

        // ---- Claude Code
        card(ui, "Claude Code", "terminal (CLI)", |ui| {
            if !p.use_cli {
                muted(ui, "This profile doesn't use Claude Code.");
                if small_button(ui, "Use Claude Code in this profile") {
                    acts.push(Act::Toggle(id.clone(), "use_cli"));
                }
                return;
            }
            let s = self.status.get(&id);
            match s.map(|s| &s.state) {
                None | Some(SignIn::Unknown) => muted(ui, "Checking sign-in..."),
                Some(SignIn::In) => {
                    let s = s.unwrap();
                    let extra: Vec<&str> =
                        [s.method.as_str(), s.org.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
                    let extra = extra.join(" · ");
                    status_line(
                        ui,
                        pal().ok,
                        "Signed in as",
                        Some(if s.email.is_empty() { "(unknown email)" } else { &s.email }),
                        (!extra.is_empty()).then_some(extra.as_str()),
                    );
                }
                Some(SignIn::Out) => {
                    status_line(ui, pal().warn, "Not signed in yet. Click Sign in to connect an account.", None, None)
                }
                Some(SignIn::NoCli) => {
                    ui.horizontal_wrapped(|ui| {
                        status_line(ui, pal().muted, "Claude Code isn't installed.", None, None);
                        if small_button(ui, "Install Claude Code") {
                            acts.push(Act::InstallCli);
                        }
                    })
                    .inner
                }
                Some(SignIn::Error(e)) => status_line(ui, pal().bad, e, None, None),
            }
            if let Some(s) = s.filter(|s| !s.config_dir.is_empty()) {
                // Sanity check: Claude Code itself says which folder it's using.
                let want = p.cli_path();
                let got = expand(&s.config_dir);
                let canon = |x: &PathBuf| std::fs::canonicalize(x).unwrap_or_else(|_| x.clone());
                if canon(&got) != canon(&want) {
                    ui.label(
                        RichText::new(format!(
                            "Heads up: Claude Code reported using {} instead of {}.",
                            tilde(&got),
                            tilde(&want)
                        ))
                        .small()
                        .color(pal().bad),
                    );
                }
            }
            ui.add_space(4.0);
            let folder =
                if p.cli_dir.is_empty() { format!("{}  (default)", paths::DEFAULT_CLI_DIR) } else { p.cli_dir.clone() };
            if info_row_open(ui, "Settings folder", &folder) {
                acts.push(Act::OpenFolder(p.cli_path()));
            }
            info_row(ui, "Starts in", if p.workdir.is_empty() { "~" } else { &p.workdir });

            let have_cli = s.is_some_and(|s| s.state != SignIn::NoCli);
            let signed_in = s.is_some_and(|s| s.state == SignIn::In);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if accent_button(ui, "Open Claude Code", have_cli) {
                    acts.push(Act::OpenCode(id.clone()));
                }
                if button(ui, "Terminal here", have_cli) {
                    acts.push(Act::OpenShell(id.clone()));
                }
                if button(ui, "Copy env", true) {
                    acts.push(Act::CopyEnv(id.clone()));
                }
                ui.add_space(10.0);
                if button(ui, if signed_in { "Switch account" } else { "Sign in" }, have_cli) {
                    acts.push(Act::SignIn(id.clone()));
                }
                if signed_in && button(ui, "Sign out", true) {
                    acts.push(Act::SignOut(id.clone()));
                }
            });
            ui.add_space(8.0);
            command_row(ui, &p.command_name(), &integrations::shell_command_path(p), !paths::bin_on_path(), |on| {
                acts.push(Act::ShellCmd(id.clone(), on))
            });
        });

        // ---- Claude Desktop
        card(ui, "Claude Desktop", "desktop app", |ui| {
            if !p.use_desktop {
                muted(ui, "This profile doesn't use Claude Desktop.");
                if small_button(ui, "Use Claude Desktop in this profile") {
                    acts.push(Act::Toggle(id.clone(), "use_desktop"));
                }
                return;
            }
            let running = self.running_desktop.contains(&id);
            let have = det.desktop.is_some();
            if loading {
                muted(ui, "Looking for Claude Desktop...");
            } else if !have {
                ui.horizontal_wrapped(|ui| {
                    status_line(ui, pal().muted, "Claude Desktop isn't installed.", None, None);
                    if small_button(ui, "How to install") {
                        acts.push(Act::DesktopDocs);
                    }
                });
            } else if running {
                status_line(ui, pal().ok, "Open now", None, None);
            } else {
                status_line(ui, pal().muted, "Not open", None, None);
            }
            ui.add_space(4.0);
            let folder = if p.desktop_dir.is_empty() {
                format!("{}  (default)", paths::default_desktop_dir())
            } else {
                p.desktop_dir.clone()
            };
            if info_row_open(ui, "Data folder", &folder) {
                acts.push(Act::OpenFolder(p.desktop_path()));
            }
            if p.use_cli {
                let mut v = p.link_code_tab;
                if checkbox(ui, &mut v, "Code tab uses this profile's Claude Code account").changed() {
                    acts.push(Act::LinkCodeTab(id.clone(), v));
                }
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if accent_button(ui, if running { "Bring to front" } else { "Open Claude Desktop" }, have) {
                    acts.push(Act::OpenDesktop(id.clone()));
                }
                if running && button(ui, "Close window", true) {
                    acts.push(Act::CloseDesktop(id.clone()));
                }
                ui.add_space(10.0);
                if button(ui, "Sign in...", have) {
                    acts.push(Act::DesktopSignIn(id.clone()));
                }
            });
            if !p.desktop_dir.is_empty() {
                ui.add_space(6.0);
                muted(ui, "First time? Use Sign in... so your login comes back to this window.");
            }
        });

        // ---- VS Code
        card(ui, "VS Code", "Claude Code extension", |ui| {
            if !p.use_cli {
                muted(
                    ui,
                    "The VS Code extension uses Claude Code's sign-in, so turn on Claude Code for this profile first (Edit).",
                );
                return;
            }
            if !p.use_vscode {
                muted(ui, "This profile doesn't use VS Code.");
                if small_button(ui, "Use VS Code in this profile") {
                    acts.push(Act::Toggle(id.clone(), "use_vscode"));
                }
                return;
            }
            let Some(v) = det.vscode.as_ref() else {
                if loading {
                    muted(ui, "Looking for VS Code...");
                } else {
                    status_line(
                        ui,
                        pal().muted,
                        "VS Code wasn't found. If it's installed somewhere unusual, pick it in Settings.",
                        None,
                        None,
                    );
                }
                return;
            };
            let uses_this = matches!(&self.vscode_current, Some(Current::Profile(x)) if *x == id);
            if uses_this {
                status_line(ui, pal().ok, &format!("Your main {} uses this profile.", v.name), None, None);
            } else {
                let who = match &self.vscode_current {
                    Some(Current::Profile(x)) => self.cfg.get(x).map(|o| o.name.clone()).unwrap_or_default(),
                    Some(Current::Other(raw)) if !raw.is_empty() => tilde(&expand(raw)),
                    _ => "an unknown setup".into(),
                };
                status_line(ui, pal().muted, &format!("Your main {} uses {who}.", v.name), None, None);
            }
            info_row(ui, "Separate window", if self.running_vscode.contains(&id) { "open now" } else { "not open" });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if accent_button(ui, "Open VS Code window", true) {
                    acts.push(Act::VsOpen(id.clone()));
                }
                if button(ui, "Open folder...", true) {
                    acts.push(Act::VsOpenFolder(id.clone()));
                }
                if !uses_this {
                    ui.add_space(10.0);
                    if button(ui, "Switch main VS Code to this", true) {
                        acts.push(Act::VsSwitch(id.clone()));
                    }
                }
            });
            ui.add_space(8.0);
            command_row(ui, &p.vscode_command_name(), &vscode::command_path(p), false, |on| {
                acts.push(Act::VsCmd(id.clone(), on))
            });
            ui.add_space(6.0);
            muted(ui, "After switching, reload VS Code: Ctrl+Shift+P, then Developer: Reload Window.");
        });

        // ---- App menu
        card(ui, "App menu", "", |ui| {
            let label = menu_label(p);
            ui.horizontal_wrapped(|ui| {
                if menu_entry_path(p).exists() {
                    ui.label(format!("“{label}” is in your app menu."));
                    if small_button(ui, "Remove") {
                        acts.push(Act::Menu(id.clone(), false));
                    }
                } else {
                    ui.label(format!("Add “{label}” to your app menu to pin it to the taskbar."));
                    if small_button(ui, "Add to app menu") {
                        acts.push(Act::Menu(id.clone(), true));
                    }
                }
            });
        });
    }

    fn run_act(&mut self, a: Act) {
        let get = |s: &App, id: &str| s.profile(id);
        match a {
            Act::Select(id) => self.selected = id,
            Act::New => self.dialog = Dialog::Edit(Box::new(EditState::new(None, &self.cfg))),
            Act::Edit(id) => {
                if let Some(p) = get(self, &id) {
                    self.dialog = Dialog::Edit(Box::new(EditState::new(Some(&p), &self.cfg)));
                }
            }
            Act::Delete(id) => {
                if self.cfg.profiles.len() == 1 {
                    self.info("You need at least one profile.");
                } else {
                    self.dialog = Dialog::Delete { id, wipe: false };
                }
            }
            Act::Settings => {
                let s = &self.cfg.settings;
                self.dialog = Dialog::Settings(Box::new(SettingsState {
                    cli: s.claude_cli.clone(),
                    desk: s.desktop_cmd.clone(),
                    term: if s.terminal.is_empty() { "Automatic".into() } else { s.terminal.clone() },
                    custom: s.terminal_custom.clone(),
                    noupd: s.disable_cli_autoupdate,
                    route: s.route_signin,
                    vscode: if s.vscode.is_empty() { "Automatic".into() } else { s.vscode.clone() },
                    tbar: s.vscode_color_titlebar,
                    taskbar: s.separate_taskbar,
                    theme: if s.theme.is_empty() { "light".into() } else { s.theme.clone() },
                }));
                self.redetect();
            }
            Act::Refresh => self.refresh(true),
            Act::Toggle(id, what) => self.toggle(&id, |p| match what {
                "use_cli" => p.use_cli = true,
                "use_desktop" => p.use_desktop = true,
                _ => p.use_vscode = true,
            }),
            Act::InstallCli => {
                let r = terminal::install_cli(&self.cfg.settings);
                self.report(r, "Installer opened in a terminal. Click Refresh when it finishes.");
            }
            Act::OpenCode(id) => {
                if let Some(p) = get(self, &id) {
                    let r = terminal::open_code(&p, &self.cfg.settings, "");
                    self.report(r, &format!("Opened Claude Code for {}.", p.name));
                }
            }
            Act::OpenShell(id) => {
                if let Some(p) = get(self, &id) {
                    let r = terminal::open_shell(&p, &self.cfg.settings);
                    self.report(r, "");
                }
            }
            Act::CopyEnv(id) => {
                if let Some(p) = get(self, &id) {
                    self.copy_env(&p);
                }
            }
            Act::SignIn(id) => {
                if let Some(p) = get(self, &id) {
                    let r = terminal::cli_signin(&p, &self.cfg.settings);
                    if self.report(r, "Sign-in opened in a terminal. This page updates when you finish.") {
                        self.watch_status(&id);
                    }
                }
            }
            Act::SignOut(id) => {
                if let Some(p) = get(self, &id) {
                    self.dialog = Dialog::Confirm {
                        title: "Sign out".into(),
                        text: format!("Sign Claude Code out of the {} profile?", p.name),
                        ok: "Sign out".into(),
                        action: Confirm::SignOut(id),
                    };
                }
            }
            Act::ShellCmd(id, on) => self.set_shell_cmd(&id, on),
            Act::OpenFolder(p) => process::open_folder(&p),
            Act::LinkCodeTab(id, v) => {
                if let Some(p) = self.cfg.get_mut(&id) {
                    p.link_code_tab = v;
                }
                self.save();
                self.ok("Saved. Takes effect next time this Claude Desktop window opens.");
            }
            Act::OpenDesktop(id) => {
                if let Some(p) = get(self, &id) {
                    self.open_desktop(&p);
                }
            }
            Act::CloseDesktop(id) => {
                if let Some(p) = get(self, &id) {
                    self.close_desktop(&p);
                }
            }
            Act::DesktopSignIn(id) => {
                if let Some(p) = get(self, &id) {
                    self.desktop_signin(&p);
                }
            }
            Act::DesktopDocs => self.ctx.open_url(egui::OpenUrl::new_tab(paths::DESKTOP_DOCS_URL)),
            Act::VsOpen(id) => {
                if let Some(p) = get(self, &id) {
                    let r = vscode::launch(&p, &self.cfg.settings, &[]);
                    if self.report(r, &format!("Opening VS Code for {}...", p.name)) {
                        self.after(3.0, Timer::RefreshRunning);
                    }
                }
            }
            Act::VsOpenFolder(id) => {
                if let Some(p) = get(self, &id) {
                    self.pick_folder(
                        FolderTarget::VsOpen,
                        p.workdir_path(),
                        &format!("Open a folder in VS Code ({})", p.name),
                    );
                }
            }
            Act::VsSwitch(id) => {
                if let (Some(p), Some(v)) = (get(self, &id), self.det.as_ref().and_then(|d| d.vscode.clone())) {
                    self.dialog = Dialog::Confirm {
                        title: "Switch VS Code".into(),
                        text: format!(
                            "Make your main {} use the “{}” Claude account?\n\nThis changes one setting \
                             (claudeCode.environmentVariables) in your VS Code settings. A backup is kept the first time.",
                            v.name, p.name
                        ),
                        ok: "Switch".into(),
                        action: Confirm::VsSwitch(id),
                    };
                }
            }
            Act::VsCmd(id, on) => self.set_vscode_cmd(&id, on),
            Act::Menu(id, on) => self.set_menu(&id, on),
        }
    }

    // ---- dialogs -----------------------------------------------------------------------

    fn draw_dialog(&mut self, ctx: &egui::Context) {
        let mut dialog = std::mem::replace(&mut self.dialog, Dialog::None);
        let mut close = false;
        let mut after: Option<Box<dyn FnOnce(&mut App)>> = None;
        let width = (ctx.screen_rect().width() - 40.0).clamp(280.0, 600.0);
        match &mut dialog {
            Dialog::None => {}
            Dialog::Info { title, text, error } => {
                let r = egui::Modal::new("info".into()).show(ctx, |ui| {
                    ui.set_width(width.min(460.0));
                    ui.label(bold(title.as_str()).size(16.0).color(if *error { pal().bad } else { pal().text }));
                    ui.add_space(8.0);
                    para(ui, text);
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if accent_button(ui, "OK", true) || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            close = true;
                        }
                    });
                });
                close |= r.should_close();
            }
            Dialog::Confirm { title, text, ok, action } => {
                let r = egui::Modal::new("confirm".into()).show(ctx, |ui| {
                    ui.set_width(width.min(460.0));
                    ui.label(bold(title.as_str()).size(16.0));
                    ui.add_space(8.0);
                    para(ui, text);
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if accent_button(ui, ok, true) {
                            let a = action.clone();
                            after = Some(Box::new(move |app: &mut App| app.run_confirm(a)));
                            close = true;
                        }
                        if button(ui, "Cancel", true) {
                            close = true;
                        }
                    });
                });
                close |= r.should_close();
            }
            Dialog::Delete { id, wipe } => {
                let Some(p) = self.profile(id) else { return };
                let folders = delete_folders(&p);
                let r = egui::Modal::new("delete".into()).show(ctx, |ui| {
                    ui.set_width(width.min(480.0));
                    ui.label(bold(format!("Delete “{}”?", p.name)).size(16.0));
                    ui.add_space(8.0);
                    para(ui, "This removes it from PFC, along with its terminal commands and app menu entry.");
                    ui.add_space(8.0);
                    if folders.is_empty() {
                        muted(ui, "Your default Claude folders are never deleted.");
                    } else {
                        checkbox(ui, wipe, "Also delete its sign-in and data folders:");
                        for f in &folders {
                            ui.label(RichText::new(format!("    {f}")).monospace());
                        }
                    }
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if accent_button(ui, "Delete", true) {
                            let (id, wipe) = (id.clone(), *wipe);
                            after = Some(Box::new(move |app: &mut App| app.delete_profile(&id, wipe)));
                            close = true;
                        }
                        if button(ui, "Cancel", true) {
                            close = true;
                        }
                    });
                });
                close |= r.should_close();
            }
            Dialog::Edit(e) => {
                let mut save = false;
                let title = if e.creating { "New profile".to_string() } else { format!("Edit {}", e.name) };
                let ok = if e.creating { "Create profile" } else { "Save" };
                let err = e.error.clone();
                let r = egui::Modal::new("edit".into()).show(ctx, |ui| {
                    let (s2, c2) = dialog_layout(
                        ui,
                        width,
                        &title,
                        ok,
                        |ui| self.edit_form(ui, e),
                        |ui| {
                            if !err.is_empty() {
                                ui.add(egui::Label::new(RichText::new(&err).color(pal().bad)).wrap());
                                ui.add_space(6.0);
                            }
                        },
                    );
                    save |= s2 || ui.input(|i| i.key_pressed(egui::Key::Enter));
                    close |= c2;
                });
                if r.should_close() {
                    close = true;
                }
                if save && self.save_edit(e) {
                    close = true;
                }
            }
            Dialog::Settings(s) => {
                let mut save = false;
                let r = egui::Modal::new("settings".into()).show(ctx, |ui| {
                    let (s2, c2) = dialog_layout(ui, width, "Settings", "Save", |ui| self.settings_form(ui, s), |_| {});
                    save |= s2;
                    close |= c2;
                });
                close |= r.should_close();
                if save {
                    let st = std::mem::replace(
                        s,
                        Box::new(SettingsState {
                            cli: String::new(),
                            desk: String::new(),
                            term: String::new(),
                            custom: String::new(),
                            noupd: false,
                            route: false,
                            vscode: String::new(),
                            tbar: false,
                            taskbar: false,
                            theme: String::new(),
                        }),
                    );
                    after = Some(Box::new(move |app: &mut App| app.save_settings(&st)));
                    close = true;
                }
            }
        }
        if !close && matches!(self.dialog, Dialog::None) {
            self.dialog = dialog;
        }
        if let Some(f) = after {
            f(self);
        }
    }

    fn edit_form(&self, ui: &mut Ui, e: &mut EditState) {
        let field = |ui: &mut Ui, text: &mut String, mono: bool| {
            let mut t = egui::TextEdit::singleline(text).desired_width(f32::INFINITY);
            if mono {
                t = t.font(TextStyle::Monospace);
            }
            ui.add(t)
        };
        ui.label("Name");
        let r = field(ui, &mut e.name, false);
        if e.focus_name {
            r.request_focus();
            e.focus_name = false;
        }
        if r.changed() {
            e.follow_name();
        }
        ui.add_space(6.0);
        ui.label("Color");
        ui.horizontal_wrapped(|ui| {
            for c in COLORS {
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                if e.color == c {
                    ui.painter().circle_stroke(rect.center(), 11.5, Stroke::new(2.0_f32, pal().text));
                }
                ui.painter().circle_filled(rect.center(), 8.0, hex(c));
                if resp.clicked() {
                    e.color = c.into();
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
        });

        let folder_row = |ui: &mut Ui,
                          label: &str,
                          use_it: &mut bool,
                          value: &mut String,
                          touched: &mut bool,
                          hint: &str,
                          target: FolderTarget| {
            ui.add_space(12.0);
            checkbox(ui, use_it, label);
            ui.add_enabled_ui(*use_it, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Folder").small().color(pal().muted));
                    let w = (ui.available_width() - 170.0).max(120.0);
                    if ui.add(egui::TextEdit::singleline(value).font(TextStyle::Monospace).desired_width(w)).changed() {
                        *touched = true;
                    }
                    if small_button(ui, "Browse") {
                        self.pick_folder(target, paths::home(), label);
                    }
                    if small_button(ui, "Use default") {
                        value.clear();
                        *touched = true;
                    }
                });
                if value.trim().is_empty() {
                    muted(ui, &format!("Empty = your normal {hint}"));
                }
            });
        };
        folder_row(
            ui,
            "Use with Claude Code (terminal)",
            &mut e.use_cli,
            &mut e.cli_dir,
            &mut e.touched_cli,
            &format!("Claude Code login ({})", paths::DEFAULT_CLI_DIR),
            FolderTarget::EditCli,
        );
        ui.add_enabled_ui(e.use_cli, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Command").small().color(pal().muted));
                let w = (ui.available_width() - 100.0).max(120.0);
                if ui.add(egui::TextEdit::singleline(&mut e.cmd).font(TextStyle::Monospace).desired_width(w)).changed()
                {
                    e.touched_cmd = true;
                }
                checkbox(ui, &mut e.mkcmd, "Create it");
            });
            muted(ui, "Type this in any terminal to run Claude Code with this profile, e.g. claude-work");
        });
        folder_row(
            ui,
            "Use with Claude Desktop",
            &mut e.use_desk,
            &mut e.desk_dir,
            &mut e.touched_desk,
            &format!("Claude Desktop ({})", paths::default_desktop_dir()),
            FolderTarget::EditDesktop,
        );
        ui.add_space(12.0);
        ui.add_enabled_ui(e.use_cli, |ui| {
            checkbox(ui, &mut e.use_vs, "Use with VS Code (Claude Code extension)");
            ui.add_enabled_ui(e.use_vs, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Command").small().color(pal().muted));
                    let w = (ui.available_width() - 100.0).max(120.0);
                    if ui
                        .add(egui::TextEdit::singleline(&mut e.vscmd).font(TextStyle::Monospace).desired_width(w))
                        .changed()
                    {
                        e.touched_vscmd = true;
                    }
                    checkbox(ui, &mut e.mkvscmd, "Create it");
                });
                muted(ui, "Opens a separate VS Code window with this profile, e.g. code-work ~/project");
            });
        });
        ui.add_space(12.0);
        ui.label("Claude Code starts in");
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 80.0).max(120.0);
            ui.add(egui::TextEdit::singleline(&mut e.workdir).font(TextStyle::Monospace).desired_width(w));
            if small_button(ui, "Browse") {
                self.pick_folder(FolderTarget::EditWorkdir, expand(&e.workdir), "Claude Code starts in");
            }
        });
        ui.add_space(4.0);
    }

    fn settings_form(&self, ui: &mut Ui, s: &mut SettingsState) {
        let det = self.det.clone().unwrap_or_default();
        ui.label("Appearance");
        ui.horizontal_wrapped(|ui| {
            for (value, label) in [("light", "Light"), ("dark", "Dark"), ("system", "Match system")] {
                if ui.selectable_label(s.theme == value, label).clicked() {
                    s.theme = value.to_string();
                }
            }
        });
        ui.add_space(12.0);
        muted(ui, "Leave a command empty to use the one that was found.");
        let mono = |ui: &mut Ui, v: &mut String| {
            ui.add(egui::TextEdit::singleline(v).font(TextStyle::Monospace).desired_width(f32::INFINITY));
        };
        ui.add_space(10.0);
        ui.label("Claude Code command");
        mono(ui, &mut s.cli);
        muted(ui, &format!("Found: {}", det.auto_cli.as_deref().unwrap_or("not installed")));
        ui.add_space(10.0);
        ui.label("Claude Desktop command");
        mono(ui, &mut s.desk);
        muted(
            ui,
            &format!(
                "Found: {}",
                det.auto_desktop.as_ref().map(|d| d.join(" ")).unwrap_or_else(|| "not installed".into())
            ),
        );
        ui.add_space(10.0);
        ui.label("Terminal app");
        let mut terms = vec!["Automatic".to_string()];
        terms.extend(det.terminals.iter().cloned());
        terms.push("custom".into());
        if !terms.contains(&s.term) {
            terms.insert(1, s.term.clone());
        }
        egui::ComboBox::from_id_salt("term").selected_text(s.term.clone()).show_ui(ui, |ui| {
            for t in terms {
                ui.selectable_value(&mut s.term, t.clone(), t);
            }
        });
        muted(ui, &format!("Automatic picks: {}", det.auto_terminal.as_deref().unwrap_or("none found")));
        if s.term == "custom" {
            ui.add_space(6.0);
            ui.label("Custom terminal");
            mono(ui, &mut s.custom);
            muted(ui, "Put {script} where the command goes, e.g. myterm -e {script}");
        }
        ui.add_space(10.0);
        ui.label("VS Code");
        let mut vs = vec!["Automatic".to_string()];
        vs.extend(det.vscodes.iter().cloned());
        if !vs.contains(&s.vscode) {
            vs.insert(1, s.vscode.clone());
        }
        egui::ComboBox::from_id_salt("vscode").selected_text(s.vscode.clone()).show_ui(ui, |ui| {
            for t in vs {
                ui.selectable_value(&mut s.vscode, t.clone(), t);
            }
        });
        muted(ui, &format!("Automatic picks: {}", det.auto_vscode.as_deref().unwrap_or("none found")));
        checkbox(ui, &mut s.tbar, "Color the title bar of profile VS Code windows");
        ui.add_space(14.0);
        checkbox(ui, &mut s.route, "Send Claude Desktop sign-in links to the profile that's signing in");
        muted(ui, "Recommended. Otherwise a new profile's sign-in opens in your default Claude window.");
        ui.add_space(8.0);
        if crate::kde::supported() {
            checkbox(ui, &mut s.taskbar, "Show each profile's Claude Desktop as its own app in the taskbar");
            muted(
                ui,
                "KDE Plasma. Each profile runs Claude Desktop from its own copy of the program, which a window rule \
                 matches. Reopen a profile's window for it to take effect.",
            );
            ui.add_space(8.0);
        }
        checkbox(ui, &mut s.noupd, "Stop Claude Code from updating itself (all profiles)");
        muted(ui, "Run 'claude update' yourself when you want to update.");
        ui.add_space(10.0);
        muted(ui, &format!("{APP_NAME} {VERSION} · settings in {}", tilde(&paths::conf_file())));
        ui.add_space(4.0);
    }
}

/// Title, a scrolling body that fits the window, then a fixed row of buttons.
/// Returns (ok clicked, cancel clicked).
fn dialog_layout(
    ui: &mut Ui,
    width: f32,
    title: &str,
    ok: &str,
    body: impl FnOnce(&mut Ui),
    above_buttons: impl FnOnce(&mut Ui),
) -> (bool, bool) {
    ui.set_width(width);
    ui.label(bold(title).size(16.0));
    ui.add_space(8.0);
    let h = (ui.ctx().screen_rect().height() - 190.0).max(120.0);
    egui::ScrollArea::vertical().max_height(h).min_scrolled_height(h.min(260.0)).auto_shrink([false, true]).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width() - 14.0);
            body(ui);
        },
    );
    ui.separator();
    above_buttons(ui);
    let (mut a, mut b) = (false, false);
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        a = accent_button(ui, ok, true);
        b = button(ui, "Cancel", true);
    });
    (a, b)
}

fn command_row(ui: &mut Ui, cmd: &str, path: &std::path::Path, path_note: bool, mut set: impl FnMut(bool)) {
    let on = path.exists() && integrations::is_managed(path);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Terminal command").small().color(pal().muted));
        ui.label(RichText::new(cmd).monospace());
        let mut want = on;
        let tip = if on { "Untick to remove this command" } else { "Tick to create this command" };
        if checkbox(ui, &mut want, RichText::new("Ready").small().color(if on { pal().ok } else { pal().muted }))
            .on_hover_text(tip)
            .changed()
        {
            set(want);
        }
    });
    if on && path_note {
        muted(ui, &format!("{} isn't on your PATH yet. Log out and back in.", tilde(&paths::bin_dir())));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
        let dark = wants_dark(ctx, &self.cfg.settings.theme);
        if dark != DARK_ON.load(std::sync::atomic::Ordering::Relaxed) {
            apply_theme(ctx, dark);
        }
        let mut acts = Vec::new();

        egui::TopBottomPanel::top("top")
            .frame(egui::Frame::new().fill(pal().bg).inner_margin(Margin::symmetric(16, 10)))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(bold(APP_NAME).size(18.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, "Settings", true) {
                            acts.push(Act::Settings);
                        }
                        if button(ui, "Refresh", true) {
                            acts.push(Act::Refresh);
                        }
                        if accent_button(ui, "New profile", true) {
                            acts.push(Act::New);
                        }
                    });
                });
            });

        let flash = self.flash.clone().filter(|(_, _, t)| t.elapsed() < Duration::from_secs(8));
        if let Some((msg, color, _)) = &flash {
            egui::TopBottomPanel::bottom("flash")
                .frame(
                    egui::Frame::new()
                        .fill(pal().card)
                        .stroke(Stroke::new(1.0_f32, pal().border))
                        .inner_margin(Margin::symmetric(16, 8)),
                )
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        dot(ui, *color, 8.0);
                        ui.add(egui::Label::new(msg.as_str()).wrap());
                    });
                });
        } else {
            self.flash = None;
        }

        egui::SidePanel::left("profiles")
            .resizable(true)
            .default_width(250.0)
            .width_range(170.0..=(ctx.screen_rect().width() * 0.45).clamp(170.0, 420.0))
            .frame(
                egui::Frame::new()
                    .fill(pal().card)
                    .stroke(Stroke::new(1.0_f32, pal().border))
                    .inner_margin(Margin::same(6)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    self.draw_list(ui, &mut acts);
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(pal().bg).inner_margin(Margin { left: 20, right: 12, top: 16, bottom: 8 }))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(("detail", &self.selected)).show(
                    ui,
                    |ui| {
                        ui.set_max_width(ui.available_width() - 8.0);
                        self.draw_detail(ui, &mut acts);
                    },
                );
            });

        for a in acts {
            self.run_act(a);
        }
        self.draw_dialog(ctx);
        self.take_screenshot(ctx);
    }
}

impl App {
    fn take_screenshot(&mut self, ctx: &egui::Context) {
        let Some((path, frames)) = self.screenshot.as_mut() else { return };
        *frames += 1;
        // let background checks finish and the layout settle first
        if *frames == 40 || (*frames > 40 && *frames % 60 == 0) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                if let Err(e) = buf.save(&*path) {
                    eprintln!("couldn't save screenshot: {e}");
                }
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

/// Whether winit will open the window on Wayland (it prefers Wayland whenever it's there).
fn on_wayland() -> bool {
    ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()))
}

pub fn run(select: Option<String>) -> Result<(), String> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_inner_size(
            std::env::var("PFC_SCREENSHOT_SIZE")
                .ok()
                .and_then(|s| s.split_once('x').and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?])))
                .unwrap_or([900.0, 680.0]),
        )
        .with_min_inner_size([520.0, 420.0]);
    // The app id ties the window to pfc-linux.desktop (and its icon) on Wayland. On X11 the
    // same setting would leave the instance half of WM_CLASS empty; left unset, the window gets
    // "pfc-linux" for both halves from the program's name.
    let program = std::env::args_os().next().map(std::path::PathBuf::from);
    let named_ok = program.as_ref().and_then(|p| p.file_name()).is_some_and(|n| n == paths::APP_ID);
    if on_wayland() || !named_ok {
        viewport = viewport.with_app_id(paths::APP_ID);
    }
    // X11 window icon (Wayland desktops take it from the menu entry instead). 128 px: a 256 px icon
    // is just over the largest property X11 accepts in one go, and the window ends up with none.
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../data/icons/png/128.png")) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(APP_NAME, options, Box::new(move |cc| Ok(Box::new(App::new(cc, select)))))
        .map_err(|e| format!("{APP_NAME} couldn't open a window ({e}). It needs a graphical session (X11 or Wayland)."))
}
