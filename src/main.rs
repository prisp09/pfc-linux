// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
use pfc_linux::config::Config;
use pfc_linux::paths::{self, APP_ID, APP_NAME, VERSION};
use pfc_linux::{desktop, doctor, integrations, migrate, process, terminal, vscode};
use std::process::ExitCode;

const HELP: &str = "\
Separate Claude accounts on one computer.

Usage: pfc-linux [OPTION]

  (no option)               open the PFC window
  --list                    list profiles
  --launch-desktop PROFILE  open Claude Desktop with a profile
  --open-code PROFILE       open Claude Code in a terminal with a profile
  --open-vscode PROFILE [PATH...]
                            open a separate VS Code window with a profile
  --vscode-switch PROFILE   make your main VS Code use a profile
  --doctor                  show what was detected (useful for bug reports)
  --remove-shortcuts        remove the terminal commands and app-menu entries this app made
                            (run before uninstalling)
  --version                 show the version
  -h, --help                show this help";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::from(2)
        }
    }
}

fn need<'a>(args: &'a [String], i: usize, flag: &str) -> Result<&'a str, String> {
    args.get(i + 1).map(String::as_str).ok_or_else(|| format!("{flag} needs a profile name. Try --list."))
}

/// Accept both "--flag value" and "--flag=value".
fn normalize(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for a in args {
        match a.split_once('=') {
            Some((k, v)) if k.starts_with("--") => {
                out.push(k.to_string());
                out.push(v.to_string());
            }
            _ => out.push(a.clone()),
        }
    }
    out
}

fn fail(msg: &str, log_prefix: &str) -> ExitCode {
    paths::log(&format!("{log_prefix}: {msg}"));
    eprintln!("{msg}");
    process::notify(msg);
    ExitCode::from(1)
}

fn run(raw: &[String]) -> Result<ExitCode, String> {
    migrate::from_old_name();
    let args = normalize(raw);
    let Some(first) = args.first() else {
        return Ok(gui(None));
    };
    match first.as_str() {
        "-h" | "--help" => println!("{APP_NAME} {VERSION}\n{HELP}"),
        "--version" | "-V" => println!("{APP_NAME} {VERSION}"),
        "--doctor" => println!("{}", doctor::report()),
        "--handle-url" => {
            let url = args.get(1).ok_or("--handle-url needs a URL")?;
            if let Err(e) = desktop::handle_url(url) {
                paths::log(&format!("handle-url failed: {e}"));
                return Ok(ExitCode::from(1));
            }
        }
        "--restore-link-handler" => desktop::restore_url_handler(&Config::load()),
        "--remove-shortcuts" => {
            let removed = integrations::remove_all_shortcuts();
            println!("{}", if removed.is_empty() { "Nothing to remove." } else { "Removed:" });
            for r in removed {
                println!("  {r}");
            }
            println!("Your Claude sign-ins and data folders were not touched.");
        }
        "--list" => {
            let cfg = Config::load_readonly();
            for p in &cfg.profiles {
                println!(
                    "{:<16} {:<20} cmd={:<18} vscode={:<16} cli={}  desktop={}",
                    p.id,
                    p.name,
                    p.command_name(),
                    p.vscode_command_name(),
                    if p.cli_dir.is_empty() { paths::DEFAULT_CLI_DIR.to_string() } else { p.cli_dir.clone() },
                    if p.desktop_dir.is_empty() { paths::default_desktop_dir() } else { p.desktop_dir.clone() },
                );
            }
        }
        flag @ ("--open-vscode" | "--vscode-switch" | "--launch-desktop" | "--open-code") => {
            let id = need(&args, 0, flag)?;
            let mut cfg = Config::load();
            let Some(p) = cfg.get(id).cloned() else {
                eprintln!("No profile called '{id}'. Try --list.");
                return Ok(ExitCode::from(2));
            };
            let result = match flag {
                "--open-vscode" => vscode::launch(&p, &cfg.settings, &args[2..]),
                "--vscode-switch" => vscode::detect(&cfg.settings)
                    .ok_or_else(|| "VS Code isn't installed.".to_string())
                    .and_then(|v| {
                        vscode::switch(&v, &p)?;
                        println!(
                            "Your main {} now uses the {} profile. Reload its windows (Ctrl+Shift+P, then Developer: Reload Window).",
                            v.name, p.name
                        );
                        Ok(())
                    }),
                "--launch-desktop" => {
                    if !p.desktop_dir.is_empty() && !p.desktop_path().exists() && cfg.settings.route_signin {
                        desktop::set_pending_signin(&p);
                        desktop::ensure_url_handler(&mut cfg);
                    }
                    desktop::launch_desktop(&p, &cfg.settings, None).inspect(|_| desktop::color_windows_after_launch(&p))
                }
                _ => terminal::open_code(&p, &cfg.settings, ""),
            };
            if let Err(e) = result {
                return Ok(fail(&e, "launch failed"));
            }
        }
        "--select" => return Ok(gui(args.get(1).cloned())),
        other => return Err(format!("Unknown option {other}. Try --help.\n(The command is {APP_ID}.)")),
    }
    Ok(ExitCode::SUCCESS)
}

fn gui(select: Option<String>) -> ExitCode {
    match pfc_linux::gui::run(select) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e, "window"),
    }
}
