// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! Moving over from the app's old name. Before it was renamed, the app was called
//! "Claude Profiles" (`claude-profiles`), and kept its files under that name.

use crate::paths::{self, APP_ID, OLD_ID, OLD_MANAGED_MARK};
use std::path::Path;

/// Move the old settings and data folders to the new name, and remove the menu entries and icons
/// the old version made (the new ones are written by `integrations::refresh`). Your profiles,
/// sign-ins and Claude data are kept; nothing outside the app's own files is touched.
pub fn from_old_name() {
    for (base, link) in [(paths::config_home(), true), (paths::data_home(), true), (paths::cache_home(), false)] {
        let (old, new) = (base.join(OLD_ID), base.join(APP_ID));
        if new.exists() || old.is_symlink() || !old.is_dir() {
            continue;
        }
        if std::fs::rename(&old, &new).is_ok() {
            // Programs started by the old version (a profile's Claude Desktop or VS Code window)
            // may still be using the old path, so it keeps pointing at the moved folder.
            if link {
                let _ = std::os::unix::fs::symlink(&new, &old);
            }
            paths::log(&format!("moved {} to {}", paths::tilde(&old), paths::tilde(&new)));
        }
    }
    let mut changed = remove_old_files(&paths::apps_dir(), |name| {
        name.starts_with(&format!("{OLD_ID}-")) && name.ends_with(".desktop")
    });
    let icons = crate::icons::theme_dir();
    for size in ["256x256", "scalable"] {
        changed |= remove_old_files(&icons.join(size).join("apps"), |name| {
            // Profile icons: claude-profiles-<id>-<color>.png
            name.strip_prefix(&format!("{OLD_ID}-")).is_some_and(|rest| rest.contains('-'))
        });
    }
    if changed {
        crate::desktop::update_desktop_db();
    }
}

fn remove_old_files(dir: &Path, wanted: impl Fn(&str) -> bool) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    let mut gone = false;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !wanted(&name) {
            continue;
        }
        let p = e.path();
        // Desktop files must carry the old version's mark; icons are named only by it.
        let ours = p.extension().is_some_and(|x| x != "desktop")
            || std::fs::read_to_string(&p).is_ok_and(|t| t.contains(OLD_MANAGED_MARK));
        if ours && std::fs::remove_file(&p).is_ok() {
            gone = true;
        }
    }
    gone
}
