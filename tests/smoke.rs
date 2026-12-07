// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! End-to-end checks with stand-in `claude`, `claude-desktop` and `code` commands in a
//! throwaway home folder. Safe to run on your own machine: nothing outside the temporary folder
//! is touched (HOME, XDG_* and PATH all point into it before anything runs).
//!
//!     cargo test --test smoke -- --nocapture

use pfc_linux::claude::{self, Shell, SignIn};
use pfc_linux::config::{Config, Profile, slugify};
use pfc_linux::{desktop, integrations, jsonc, paths, process, terminal, vscode};
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};

struct Checks {
    results: Vec<(String, bool)>,
}

impl Checks {
    fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Debug) {
        println!("  {}  {name}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            println!("        {detail:?}");
        }
        self.results.push((name.into(), ok));
    }
}

fn fake(bin: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let p = bin.join(name);
    std::fs::write(&p, body).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn wait_for(mut cond: impl FnMut() -> bool, secs: f64) -> bool {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    while Instant::now() < end {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    cond()
}

fn creds(folder: &Path, email: &str) {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(
        folder.join(".credentials.json"),
        format!("Login method: Claude Pro account\nOrganization: Test\nEmail: {email}\n"),
    )
    .unwrap();
}

fn sleeper() -> &'static str {
    // a process that keeps its arguments visible in /proc, like the real Electron apps
    // (the trailing ':' stops bash from exec'ing sleep and dropping our argv)
    "bash -c 'sleep 60; :' stand-in"
}

/// Only processes started by this test (their HOME is the fake one). The default profile's
/// Claude Desktop detection would otherwise also see a real Claude Desktop that's running on
/// this computer, and the test must never close it.
fn ours(pids: Vec<u32>, home: &Path) -> Vec<u32> {
    let want = format!("HOME={}", home.display()).into_bytes();
    pids.into_iter()
        .filter(|p| {
            std::fs::read(format!("/proc/{p}/environ"))
                .is_ok_and(|e| e.split(|b| *b == 0).any(|kv| kv == want.as_slice()))
        })
        .collect()
}

fn stop(pids: Vec<u32>) {
    for p in pids {
        process::terminate(p);
    }
}

/// One test, run in order: the steps share a fake home and environment variables.
#[test]
fn smoke() {
    let tmp = std::env::temp_dir().join(format!("pfc-linux-test-{}", paths::random_hex()));
    let home = tmp.join("home");
    let bin = tmp.join("bin");
    let log = tmp.join("calls.log");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    let orig_path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into());
    // SAFETY: this is the only test in this binary, and it sets the environment up front.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("PATH", format!("{}:{orig_path}", bin.display()));
        std::env::set_var("XDG_CURRENT_DESKTOP", "GNOME");
        for k in [
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
            "CLAUDE_CONFIG_DIR",
            "TERMINAL",
            "VSCODE_IPC_HOOK_CLI",
        ] {
            std::env::remove_var(k);
        }
    }
    let calls = || std::fs::read_to_string(&log).unwrap_or_default();
    let l = log.display();

    fake(
        &bin,
        "claude",
        &format!(
            r#"#!/bin/sh
D="${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}"
case "$1 $2 $3" in
  "auth status --text") if [ -f "$D/.credentials.json" ]; then cat "$D/.credentials.json"; else echo "Not logged in" >&2; exit 1; fi;;
  "auth status "*) if [ -f "$D/.credentials.json" ]; then printf '{{"loggedIn": true, "configDirectory": "%s"}}\n' "$D";
                   else printf '{{"loggedIn": false, "configDirectory": "%s"}}\n' "$D"; exit 1; fi;;
  *) echo "claude $* CLAUDE_CONFIG_DIR=${{CLAUDE_CONFIG_DIR:-unset}}" >> {l};;
esac
"#
        ),
    );
    fake(
        &bin,
        "claude-desktop",
        &format!(
            "#!/usr/bin/env bash\necho \"desktop $* CLAUDE_CONFIG_DIR=${{CLAUDE_CONFIG_DIR:-unset}}\" >> {l}\nexec -a /usr/lib/claude-desktop/claude-desktop {} \"$@\"\n",
            sleeper()
        ),
    );
    fake(
        &bin,
        "code",
        &format!(
            "#!/usr/bin/env bash\necho \"code $* CLAUDE_CONFIG_DIR=${{CLAUDE_CONFIG_DIR:-unset}} IPC=${{VSCODE_IPC_HOOK_CLI:-unset}}\" >> {l}\nexec -a /usr/share/code/code {} \"$@\"\n",
            sleeper()
        ),
    );
    // hides the system's default terminal on Debian-family distros, so the desktop's own is picked
    fake(&bin, "x-terminal-emulator", "#!/bin/sh\nexit 1\n");
    fake(&bin, "gnome-terminal", &format!("#!/bin/sh\necho \"terminal $*\" >> {l}\n"));
    // Stand-ins so the test never changes the real link handler or desktop database.
    let mime = tmp.join("mime-default");
    fake(
        &bin,
        "xdg-mime",
        &format!(
            "#!/bin/sh\nif [ \"$1\" = query ]; then cat {m} 2>/dev/null; else echo \"$2\" > {m}; fi\n",
            m = mime.display()
        ),
    );
    fake(&bin, "update-desktop-database", "#!/bin/sh\n");

    let mut c = Checks { results: vec![] };
    println!("PFC {} - test home: {}\n", paths::VERSION, home.display());

    println!("Moving over from the old name");
    {
        let old_conf = home.join(".config/claude-profiles");
        let apps = home.join(".local/share/applications");
        let icons = home.join(".local/share/icons/hicolor/256x256/apps");
        for d in [&old_conf, &apps, &icons] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(old_conf.join("marker"), "x").unwrap();
        std::fs::write(apps.join("claude-profiles-work.desktop"), "[Desktop Entry]\n# claude-profiles:managed\n")
            .unwrap();
        std::fs::write(apps.join("claude-profiles-mine.desktop"), "[Desktop Entry]\nName=Not ours\n").unwrap();
        std::fs::write(icons.join("claude-profiles-work-c96442.png"), "png").unwrap();
        pfc_linux::migrate::from_old_name();
        let new_conf = home.join(".config/pfc-linux");
        c.check(
            "moves the old settings folder and leaves a link",
            new_conf.join("marker").is_file() && old_conf.is_symlink() && old_conf.join("marker").is_file(),
            (),
        );
        c.check(
            "removes the old version's menu entries and icons only",
            !apps.join("claude-profiles-work.desktop").exists()
                && apps.join("claude-profiles-mine.desktop").exists()
                && !icons.join("claude-profiles-work-c96442.png").exists(),
            (),
        );
        pfc_linux::migrate::from_old_name();
        c.check("running it again changes nothing", new_conf.join("marker").is_file(), ());
        let _ = std::fs::remove_file(new_conf.join("marker"));
        let _ = std::fs::remove_file(apps.join("claude-profiles-mine.desktop"));
    }

    println!("First run");
    creds(&home.join(".claude"), "me@personal.test");
    creds(&home.join(".claude-work"), "me@work.test");
    let mut cfg = Config::load();
    let ids: Vec<_> = cfg.profiles.iter().map(|p| p.id.clone()).collect();
    c.check("creates the default profile", ids[0] == "default" && cfg.first_run, &ids);
    c.check("finds an existing ~/.claude-work folder", ids.contains(&"work".into()), &ids);
    c.check("reserved names get a suffix", slugify("Desktop") == "desktop-profile", ());
    c.check("profiles are saved", Config::load().profiles.len() == cfg.profiles.len(), ());
    let work = cfg.get("work").unwrap().clone();
    let personal = cfg.get("default").unwrap().clone();

    println!("Sign-in status");
    let s = claude::cli_status(&work, &cfg.settings);
    c.check("work profile shows its own account", s.state == SignIn::In && s.email == "me@work.test", &s);
    c.check("Claude Code reports the profile's folder", Path::new(&s.config_dir) == home.join(".claude-work"), &s);
    let s = claude::cli_status(&personal, &cfg.settings);
    c.check("default profile shows the personal account", s.email == "me@personal.test", &s);
    let mut new = Profile::new("Client X", false, None);
    new.id = "client-x".into();
    c.check("a new profile isn't signed in", claude::cli_status(&new, &cfg.settings).state == SignIn::Out, ());

    println!("Terminal commands");
    for (name, want) in [
        ("claude", "real"),
        ("code", "real"),
        ("bad name", "letters"),
        ("ls", "already"),
        ("cw", ""),
        ("claude-personal", "already uses"),
    ] {
        let msg = integrations::validate_command_name(name, &work.id, &cfg, None);
        let ok = if want.is_empty() { msg.is_none() } else { msg.as_deref().is_some_and(|m| m.contains(want)) };
        c.check(
            &format!("command name {name:?} {}", if want.is_empty() { "is allowed" } else { "is refused" }),
            ok,
            &msg,
        );
    }
    let mut work = work;
    work.command = "cw".into();
    cfg.get_mut("work").unwrap().command = "cw".into();
    integrations::write_shell_command(&work, &cfg.settings).unwrap();
    let _ = std::process::Command::new(paths::bin_dir().join("cw")).arg("hello").output();
    c.check(
        "cw runs Claude Code with the work folder",
        calls().contains(&format!("CLAUDE_CONFIG_DIR={}", home.join(".claude-work").display())),
        calls(),
    );
    std::fs::write(paths::bin_dir().join("someone-elses"), "#!/bin/sh\n").unwrap();
    c.check(
        "won't overwrite a command it didn't create",
        integrations::validate_command_name("someone-elses", &work.id, &cfg, None)
            .is_some_and(|m| m.contains("isn't from PFC")),
        (),
    );

    println!("Shells");
    let mut tricky = work.clone();
    tricky.cli_dir = "~/it's a test".into();
    let want = home.join("it's a test").display().to_string();
    let mut noupd = cfg.settings.clone();
    noupd.disable_cli_autoupdate = true;
    for (sh, prog) in [(Shell::Posix, "bash"), (Shell::Fish, "fish"), (Shell::Nu, "nu")] {
        if paths::which(prog).is_none() {
            println!("  SKIP  {prog} not installed");
            continue;
        }
        let run = |code: String, extra: Option<&str>| {
            let mut cmd = std::process::Command::new(prog);
            cmd.arg("-c").arg(code);
            if let Some(v) = extra {
                cmd.env("CLAUDE_CONFIG_DIR", v);
            }
            let o = cmd.output().unwrap();
            String::from_utf8_lossy(&o.stdout).trim().to_string() + &String::from_utf8_lossy(&o.stderr)
        };
        let echo = if sh == Shell::Nu {
            "print $\"($env.CLAUDE_CONFIG_DIR)|($env.DISABLE_AUTOUPDATER)\""
        } else {
            "echo \"$CLAUDE_CONFIG_DIR|$DISABLE_AUTOUPDATER\""
        };
        let out = run(claude::shell_exports(&tricky, &noupd, sh).join("\n") + "\n" + echo, None);
        c.check(&format!("Copy env works in {prog} (even with a quote in the path)"), out == format!("{want}|1"), &out);
        let echo = if sh == Shell::Nu {
            "print $\"[($env.CLAUDE_CONFIG_DIR? | default '')]\""
        } else {
            "echo \"[$CLAUDE_CONFIG_DIR]\""
        };
        let out =
            run(claude::shell_exports(&personal, &cfg.settings, sh).join("\n") + "\n" + echo, Some("/should/go/away"));
        c.check(&format!("Copy env for the default profile clears the setting in {prog}"), out == "[]", &out);
    }
    if let Some(fish) = paths::which("fish") {
        let hidden = tmp.join("fish-only-bin");
        std::fs::create_dir_all(&hidden).unwrap();
        std::fs::copy(bin.join("claude"), hidden.join("claude")).unwrap();
        std::fs::create_dir_all(home.join(".config/fish")).unwrap();
        std::fs::write(home.join(".config/fish/config.fish"), format!("fish_add_path {}\n", hidden.display())).unwrap();
        let saved_path = std::env::var("PATH").unwrap();
        let saved_shell = std::env::var("SHELL").ok();
        unsafe {
            std::env::set_var("SHELL", &fish);
            std::env::set_var("PATH", "/usr/bin:/bin");
        }
        claude::clear_shell_cache();
        let found = claude::find_cli(&cfg.settings);
        unsafe {
            std::env::set_var("PATH", saved_path);
            match saved_shell {
                Some(s) => std::env::set_var("SHELL", s),
                None => std::env::remove_var("SHELL"),
            }
        }
        claude::clear_shell_cache();
        c.check(
            "finds Claude Code that's only on fish's PATH",
            found == Some(hidden.join("claude").display().to_string()),
            &found,
        );
    }

    println!("Terminals");
    let t = terminal::detect_terminal(&cfg.settings);
    c.check("picks the desktop's own terminal", t.as_ref().is_some_and(|t| t.name() == "gnome-terminal"), &t);
    terminal::open_code(&work, &cfg.settings, "").unwrap();
    c.check("Open Claude Code launches a terminal", wait_for(|| calls().contains("terminal -- "), 10.0), calls());

    println!("Claude Desktop");
    desktop::launch_desktop(&work, &cfg.settings, None).unwrap();
    desktop::launch_desktop(&personal, &cfg.settings, None).unwrap();
    let flag = format!("--user-data-dir={}", home.join(".config/Claude-work").display());
    c.check("work window gets its own data folder", wait_for(|| calls().contains(&flag), 10.0), calls());
    c.check(
        "detects both windows",
        wait_for(
            || !desktop::desktop_pids(&work).is_empty() && !ours(desktop::desktop_pids(&personal), &home).is_empty(),
            10.0,
        ),
        (),
    );
    let (a, b) = (desktop::desktop_pids(&work), ours(desktop::desktop_pids(&personal), &home));
    c.check("tells the two windows apart", !b.is_empty() && a.iter().all(|p| !b.contains(p)), (&a, &b));
    c.check(
        "work window gets the work Claude Code account",
        calls().lines().any(|l| {
            l.contains("Claude-work")
                && l.contains(&format!("CLAUDE_CONFIG_DIR={}", home.join(".claude-work").display()))
        }),
        calls(),
    );
    desktop::quit_desktop(&work);
    stop(ours(desktop::desktop_pids(&personal), &home));
    c.check("closes a profile's window", wait_for(|| desktop::desktop_pids(&work).is_empty(), 10.0), ());

    println!("Sign-in link routing");
    std::fs::write(&mime, "claude-desktop.desktop\n").unwrap();
    c.check(
        "registers the link router",
        desktop::ensure_url_handler(&mut cfg) && desktop::xdg_default_handler() == paths::URL_HANDLER_DESKTOP,
        desktop::xdg_default_handler(),
    );
    c.check(
        "remembers the previous handler",
        cfg.settings.prev_url_handler == "claude-desktop.desktop",
        &cfg.settings.prev_url_handler,
    );
    // (a system-wide install provides it in /usr/share/applications instead)
    let router = std::fs::read_to_string(paths::apps_dir().join(paths::URL_HANDLER_DESKTOP))
        .or_else(|_| std::fs::read_to_string(Path::new("/usr/share/applications").join(paths::URL_HANDLER_DESKTOP)))
        .unwrap_or_default();
    c.check("router entry calls --handle-url", router.contains("--handle-url %u"), &router);
    cfg.save().unwrap();
    std::fs::write(&log, "").unwrap();
    desktop::set_pending_signin(&work);
    desktop::handle_url("claude://claude.ai/login/callback?code=SECRET").unwrap();
    wait_for(|| calls().lines().count() >= 1, 10.0);
    desktop::handle_url("claude://claude.ai/new").unwrap();
    wait_for(|| calls().lines().count() >= 2, 10.0);
    let text = calls();
    let lines: Vec<&str> = text.lines().collect();
    c.check(
        "sign-in link goes to the profile signing in",
        lines.len() >= 2 && lines[0].contains("Claude-work") && lines[0].contains("code=SECRET"),
        &lines,
    );
    c.check("other links go to normal Claude", lines.len() >= 2 && !lines[1].contains("--user-data-dir"), &lines);
    let logtext = std::fs::read_to_string(paths::log_file()).unwrap_or_default();
    c.check("sign-in codes never reach the log", !logtext.contains("SECRET"), ());
    desktop::restore_url_handler(&cfg);
    c.check(
        "hands links back to Claude Desktop",
        desktop::xdg_default_handler() == "claude-desktop.desktop",
        desktop::xdg_default_handler(),
    );
    desktop::quit_desktop(&work);
    stop(ours(desktop::desktop_pids(&personal), &home));

    println!("App menu");
    integrations::write_menu_entry(&work, &cfg.settings).unwrap();
    let entry = integrations::menu_entry_path(&work);
    c.check("menu entry written", entry.exists(), ());
    if let Some(v) = paths::which("desktop-file-validate") {
        let o = std::process::Command::new(v).arg(&entry).output().unwrap();
        c.check("menu entry passes desktop-file-validate", o.status.success(), String::from_utf8_lossy(&o.stdout));
    }
    let icon_line = || {
        integrations::write_menu_entry(&work, &cfg.settings).unwrap();
        let text = std::fs::read_to_string(&entry).unwrap();
        text.lines().find_map(|l| l.strip_prefix("Icon=")).unwrap_or("").to_string()
    };
    let hex = work.color.trim_start_matches('#').to_lowercase();
    let icon = icon_line();
    let theme = home.join(".local/share/icons/hicolor");
    let file = ["256x256/apps", "scalable/apps"]
        .iter()
        .flat_map(|d| ["png", "svg"].map(|e| theme.join(d).join(format!("{icon}.{e}"))))
        .find(|p| p.is_file());
    c.check(
        "menu entry names an icon in the profile's color, installed in the icon theme",
        icon == format!("pfc-linux-work-{hex}") && file.is_some(),
        (&icon, &file),
    );
    unsafe { std::env::set_var("XDG_CURRENT_DESKTOP", "KDE") };
    let icon = icon_line();
    unsafe { std::env::set_var("XDG_CURRENT_DESKTOP", "GNOME") };
    c.check("on KDE the menu entry names the icon file itself", Some(Path::new(&icon)) == file.as_deref(), &icon);

    println!("VS Code");
    let user = home.join(".config/Code/User");
    std::fs::create_dir_all(&user).unwrap();
    std::fs::create_dir_all(home.join(".vscode/extensions")).unwrap();
    std::fs::write(
        user.join("settings.json"),
        r#"// my settings
{
    "editor.fontSize": 14, // comfy
    "http.proxy": "http://example.com//not-a-comment",
    "claudeCode.environmentVariables": [ { "name": "ANTHROPIC_MODEL", "value": "x" } ],
    "files.exclude": { "**/.git": true, },
}
"#,
    )
    .unwrap();
    std::fs::write(user.join("keybindings.json"), "[]").unwrap();
    vscode::clear_cache();
    let v = vscode::detect(&cfg.settings);
    c.check("finds VS Code", v.as_ref().is_some_and(|v| v.config == home.join(".config/Code")), &v);
    let v = v.unwrap();
    vscode::switch(&v, &work).unwrap();
    let main = std::fs::read_to_string(user.join("settings.json")).unwrap();
    let data = jsonc::parse(&main).unwrap();
    let envs = data[vscode::ENV_SETTING].as_array().unwrap().clone();
    c.check(
        "switch sets the work folder",
        envs.contains(&json!({"name": "CLAUDE_CONFIG_DIR", "value": home.join(".claude-work").display().to_string()})),
        &envs,
    );
    c.check(
        "switch keeps comments and other settings",
        main.contains("// comfy")
            && data["editor.fontSize"] == 14
            && envs.contains(&json!({"name": "ANTHROPIC_MODEL", "value": "x"})),
        &main,
    );
    c.check("switch keeps a backup", user.join("settings.json.before-pfc-linux").exists(), ());
    c.check(
        "knows which profile main VS Code uses",
        matches!(vscode::current_profile(&v, &cfg), vscode::Current::Profile(ref id) if id == "work"),
        (),
    );
    vscode::switch(&v, &personal).unwrap();
    let data = jsonc::parse(&std::fs::read_to_string(user.join("settings.json")).unwrap()).unwrap();
    c.check(
        "switching back removes only that setting",
        data[vscode::ENV_SETTING] == json!([{"name": "ANTHROPIC_MODEL", "value": "x"}]),
        &data,
    );

    // VS Code's leftover unsaved copy of the generated settings file (it made VS Code refuse to save
    // settings until you saved the file by hand).
    let inst = vscode::instance_dir(&work);
    let stale = inst.join("Backups/abc/vscode-userdata/123");
    std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
    std::fs::write(&stale, format!("vscode-userdata:{} {{}}\n{{}}", inst.join("User/settings.json").display()))
        .unwrap();
    let other = inst.join("Backups/abc/vscode-userdata/456");
    std::fs::write(&other, "vscode-userdata:/somewhere/else.json {}\n{}").unwrap();
    std::fs::write(&log, "").unwrap();
    unsafe { std::env::set_var("VSCODE_IPC_HOOK_CLI", "/tmp/fake.sock") }; // as if run from a VS Code terminal
    vscode::launch(&work, &cfg.settings, &[home.display().to_string()]).unwrap();
    unsafe { std::env::remove_var("VSCODE_IPC_HOOK_CLI") };
    wait_for(|| calls().contains("code "), 10.0);
    let line = calls();
    c.check("drops VS Code's stale unsaved copy of the settings", !stale.exists() && other.exists(), ());
    c.check(
        "separate window has its own instance folder",
        line.contains(&format!("--user-data-dir={}", inst.display())),
        &line,
    );
    c.check(
        "separate window shares your extensions",
        line.contains(&format!("--extensions-dir={}", home.join(".vscode/extensions").display())),
        &line,
    );
    c.check(
        "separate window runs with the work account",
        line.contains(&format!("CLAUDE_CONFIG_DIR={}", home.join(".claude-work").display())),
        &line,
    );
    c.check("doesn't reuse the VS Code it was started from", line.contains("IPC=unset"), &line);
    let isettings = jsonc::parse(&std::fs::read_to_string(inst.join("User/settings.json")).unwrap()).unwrap();
    c.check("separate window copies your settings", isettings["editor.fontSize"] == 14, ());
    c.check(
        "separate window's extension uses the work account",
        isettings[vscode::ENV_SETTING]
            .as_array()
            .unwrap()
            .contains(&json!({"name": "CLAUDE_CONFIG_DIR", "value": home.join(".claude-work").display().to_string()})),
        (),
    );
    c.check(
        "keybindings are shared",
        std::fs::symlink_metadata(inst.join("User/keybindings.json")).is_ok_and(|m| m.file_type().is_symlink()),
        (),
    );
    c.check("leaves extensions.autoUpdate to VS Code", isettings.get("extensions.autoUpdate").is_none(), ());
    c.check("detects the separate window", wait_for(|| !vscode::pids(&work).is_empty(), 10.0), ());
    let sfile = inst.join("User/settings.json");
    std::fs::write(&sfile, "// VS Code's copy\n{}\n").unwrap();
    vscode::launch(&work, &cfg.settings, &[]).unwrap();
    c.check(
        "doesn't touch the settings while that window is open",
        std::fs::read_to_string(&sfile).is_ok_and(|t| t.starts_with("// VS Code's copy")),
        (),
    );
    for pid in vscode::pids(&work) {
        process::terminate(pid);
    }

    println!("VS Code builds");
    let install = tmp.join("opt/code-oss");
    std::fs::create_dir_all(install.join("bin")).unwrap();
    std::fs::create_dir_all(install.join("resources/app")).unwrap();
    std::fs::write(
        install.join("resources/app/product.json"),
        json!({"nameShort": "Code - OSS", "nameLong": "Code - OSS", "dataFolderName": ".vscode-oss"}).to_string(),
    )
    .unwrap();
    std::fs::write(install.join("bin/code"), "#!/bin/sh\n").unwrap();
    let product = vscode::find_product_json(&install.join("bin/code"), &[]);
    c.check(
        "reads folders from product.json (Arch Code - OSS)",
        product.as_ref().is_some_and(|p| p.name_short == "Code - OSS" && p.data_folder == ".vscode-oss"),
        &product,
    );

    println!("KDE taskbar entries");
    std::fs::write(bin.join("qdbus6"), format!("#!/bin/sh\necho \"qdbus6 $*\" >> {}\n", log.display())).unwrap();
    process::run(
        &["chmod".into(), "+x".into(), bin.join("qdbus6").display().to_string()],
        None,
        Duration::from_secs(5),
    )
    .unwrap();
    unsafe {
        std::env::set_var("XDG_CURRENT_DESKTOP", "KDE");
        std::env::set_var("XDG_SESSION_TYPE", "wayland");
        std::env::set_var("KDE_SESSION_VERSION", "6");
    }
    let rules = home.join(".config/kwinrulesrc");
    std::fs::write(&rules, "[General]\nOrder=mine\n\n[mine]\nDescription=Mine\nwmclass=game\n").unwrap();
    let mut kcfg = cfg.clone();
    kcfg.get_mut("work").unwrap().menu_entry = false;
    kcfg.get_mut("default").unwrap().menu_entry = true;
    pfc_linux::kde::sync(&kcfg);
    let text = std::fs::read_to_string(&rules).unwrap();
    c.check(
        "a profile with a menu entry gets that entry's name and icon in the taskbar",
        text.contains("desktopfile=pfc-linux-default\n"),
        &text,
    );
    c.check(
        "adds a window rule per profile and keeps yours",
        text.contains("[mine]\nDescription=Mine\nwmclass=game")
            && text.contains("Order=mine,pfc-linux-default,pfc-linux-work")
            && text.contains("desktopfile=pfc-linux-window-work")
            && text.contains("wmclass=^claude-desktop-work[ ]"),
        &text,
    );
    let wentry = paths::apps_dir().join("pfc-linux-window-work.desktop");
    let wtext = std::fs::read_to_string(&wentry).unwrap_or_default();
    c.check(
        "the window's app is \"Claude (Work)\", hidden from the menu",
        wtext.contains("Name=Claude (Work)")
            && wtext.contains("NoDisplay=true")
            && wtext.contains("--launch-desktop work"),
        &wtext,
    );
    c.check("tells KWin to reload its rules", calls().contains("qdbus6 org.kde.KWin /KWin reconfigure"), calls());
    let install = tmp.join("opt/claude-desktop");
    std::fs::create_dir_all(install.join("resources")).unwrap();
    std::fs::write(install.join("resources/app.asar"), "").unwrap();
    std::fs::copy("/bin/sleep", install.join("claude-desktop")).unwrap();
    std::fs::write(install.join("icudtl.dat"), "x").unwrap();
    let own = pfc_linux::kde::program_for(&work, &[install.join("claude-desktop").display().to_string()]);
    let exe = own.as_ref().ok().map(|v| std::path::PathBuf::from(&v[0]));
    c.check(
        "runs Claude Desktop from the profile's own copy",
        exe.as_ref().is_some_and(|e| {
            e.ends_with("work/claude-desktop-work")
                && std::fs::read(e).ok() == std::fs::read(install.join("claude-desktop")).ok()
                && e.parent().unwrap().join("icudtl.dat").is_symlink()
                && e.parent().unwrap().join("resources").is_symlink()
        }),
        &own,
    );
    c.check(
        "its windows count as that profile's Claude Desktop",
        exe.as_ref().is_some_and(|e| desktop::looks_like_desktop(&[format!("{} --user-data-dir=/x", e.display())])),
        (),
    );
    unsafe { std::env::set_var("XDG_CURRENT_DESKTOP", "GNOME") };
    pfc_linux::kde::sync(&kcfg);
    let text = std::fs::read_to_string(&rules).unwrap();
    c.check(
        "elsewhere it takes its rules, entries and copies out again",
        text == "[General]\nOrder=mine\n\n[mine]\nDescription=Mine\nwmclass=game\n"
            && !wentry.exists()
            && !pfc_linux::kde::copies_dir().join("work").exists(),
        &text,
    );

    println!("Uninstall cleanup");
    vscode::write_command(&work).unwrap();
    let removed = integrations::remove_all_shortcuts();
    c.check(
        "removes its commands and menu entries",
        removed.iter().any(|r| r.ends_with("/cw")) && !paths::bin_dir().join("cw").exists() && !entry.exists(),
        &removed,
    );
    c.check("leaves files it didn't create", paths::bin_dir().join("someone-elses").exists(), ());
    c.check(
        "never touches sign-ins",
        home.join(".claude-work/.credentials.json").exists() && home.join(".claude/.credentials.json").exists(),
        (),
    );

    // cleanup: stop anything still running from the temp folder
    let t = tmp.display().to_string();
    for (pid, args) in process::cmdlines() {
        if pid != std::process::id() && args.iter().any(|a| a.contains(&t)) {
            process::terminate(pid);
        }
    }
    desktop::quit_desktop(&work);
    stop(ours(desktop::desktop_pids(&personal), &home));
    let _ = std::fs::remove_dir_all(&tmp);

    let failed: Vec<_> = c.results.iter().filter(|r| !r.1).map(|r| r.0.clone()).collect();
    println!("\n{}/{} checks passed", c.results.len() - failed.len(), c.results.len());
    assert!(failed.is_empty(), "failed: {failed:?}");
}
