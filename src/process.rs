// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! Starting programs and reading /proc.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub type Env = HashMap<OsString, OsString>;

pub fn current_env() -> Env {
    std::env::vars_os().collect()
}

pub struct Output {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug)]
pub enum RunError {
    Timeout,
    Io(std::io::Error),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Timeout => write!(f, "timed out"),
            RunError::Io(e) => write!(f, "{e}"),
        }
    }
}

/// Run a program, capture its output, give up after `timeout`.
pub fn run(argv: &[String], env: Option<&Env>, timeout: Duration) -> Result<Output, RunError> {
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(env) = env {
        cmd.env_clear().envs(env);
    }
    // Own process group, so a timeout can stop everything it started.
    cmd.process_group(0);
    let mut child = cmd.spawn().map_err(RunError::Io)?;
    let mut out = child.stdout.take().expect("piped");
    let mut err = child.stderr.take().expect("piped");
    let t_out = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = out.read_to_end(&mut s);
        s
    });
    let t_err = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = err.read_to_end(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait().map_err(RunError::Io)? {
            Some(st) => break st,
            None if start.elapsed() > timeout => {
                kill_group(child.id() as i32);
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::Timeout);
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    // A program may leave children holding the pipes open; don't wait on them forever.
    let stdout = join_with_deadline(t_out, Duration::from_secs(2));
    let stderr = join_with_deadline(t_err, Duration::from_secs(2));
    Ok(Output {
        status: status.code(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

fn join_with_deadline(h: std::thread::JoinHandle<Vec<u8>>, d: Duration) -> Vec<u8> {
    let start = Instant::now();
    while !h.is_finished() {
        if start.elapsed() > d {
            return Vec::new();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    h.join().unwrap_or_default()
}

fn kill_group(pgid: i32) {
    let _ = Command::new("kill").args(["-TERM", "--", &format!("-{pgid}")]).stderr(Stdio::null()).status();
}

/// Start a program in the background, detached from us (its own session).
pub fn spawn_detached(argv: &[String], env: Option<&Env>, log: Option<&Path>) -> std::io::Result<u32> {
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]).stdin(Stdio::null());
    match log.and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok()) {
        Some(f) => {
            let f2 = f.try_clone()?;
            cmd.stdout(f).stderr(f2);
        }
        None => {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }
    if let Some(env) = env {
        cmd.env_clear().envs(env);
    }
    unsafe {
        cmd.pre_exec(|| {
            // setsid(): survive this app closing, like start_new_session=True in Python.
            unsafe extern "C" {
                fn setsid() -> i32;
            }
            setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    let id = child.id();
    // Reap it in the background so it never lingers as a zombie while we run.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(id)
}

/// (pid, argv) of every process we can see.
pub fn cmdlines() -> Vec<(u32, Vec<String>)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/proc") else { return out };
    for e in rd.flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
        let Ok(raw) = std::fs::read(e.path().join("cmdline")) else { continue };
        if raw.is_empty() {
            continue;
        }
        let args: Vec<String> =
            raw.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
        out.push((pid, args));
    }
    out
}

/// Electron (Claude Desktop, VS Code) rewrites its process title, so its whole command line can show
/// up as one string with spaces instead of separate arguments. These helpers handle both forms.
fn joined(args: &[String]) -> String {
    format!(" {} ", args.join(" "))
}

/// Whether the command line has exactly this argument.
pub fn has_arg(args: &[String], arg: &str) -> bool {
    if args.iter().any(|a| a == arg) {
        return true;
    }
    // In a one-string title the argument must be followed by the end, another option or a link, so
    // "--user-data-dir=/a/Claude" doesn't match a title for "/a/Claude work".
    let all = joined(args);
    let needle = format!(" {arg} ");
    all.match_indices(&needle).any(|(i, _)| {
        let rest = &all[i + needle.len()..];
        let next = rest.split(' ').next().unwrap_or("");
        rest.is_empty() || next.starts_with("--") || next.contains("://")
    })
}

/// Whether an argument starts with this prefix.
pub fn has_arg_prefix(args: &[String], prefix: &str) -> bool {
    args.iter().any(|a| a.starts_with(prefix)) || joined(args).contains(&format!(" {prefix}"))
}

/// The program that was run.
pub fn program(args: &[String]) -> &str {
    let first = args.first().map(String::as_str).unwrap_or("");
    if args.len() == 1 { first.split(" --").next().unwrap_or(first) } else { first }
}

pub fn terminate(pid: u32) -> bool {
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    unsafe { kill(pid as i32, 15) == 0 }
}

/// Show a desktop notification (best effort).
pub fn notify(msg: &str) {
    if crate::paths::which("notify-send").is_some() {
        let _ = run(&["notify-send".into(), crate::paths::APP_NAME.into(), msg.into()], None, Duration::from_secs(5));
    }
}

/// Open a folder or URL with the desktop's default app.
pub fn open_with_desktop(target: &str) {
    if let Some(p) = crate::paths::which("xdg-open") {
        let _ = spawn_detached(&[p.display().to_string(), target.into()], None, None);
    } else if let Some(p) = crate::paths::which("gio") {
        let _ = spawn_detached(&[p.display().to_string(), "open".into(), target.into()], None, None);
    }
}

pub fn open_folder(p: &Path) {
    let _ = std::fs::create_dir_all(p);
    open_with_desktop(&p.display().to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn rewritten_titles() {
        let title = v(&["/usr/lib/claude-desktop/claude-desktop --user-data-dir=/h/Claude work --type=gpu"]);
        assert!(has_arg(&title, "--user-data-dir=/h/Claude work"));
        assert!(!has_arg(&title, "--user-data-dir=/h/Claude"));
        assert!(has_arg_prefix(&title, "--type="));
        assert_eq!(program(&title), "/usr/lib/claude-desktop/claude-desktop");
        let normal = v(&["/usr/bin/code", "--user-data-dir=/x"]);
        assert!(has_arg(&normal, "--user-data-dir=/x") && !has_arg(&normal, "--user-data-dir=/"));
        assert_eq!(program(&normal), "/usr/bin/code");
    }
}
