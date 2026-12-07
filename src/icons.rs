// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! Each profile gets Claude Desktop's own icon recolored to the profile's color, so "Claude (Work)"
//! and "Claude (Personal)" are easy to tell apart in app menus, launchers and docks, and (on X11)
//! on the profile's open Claude Desktop windows. The picture is made from the icon your Claude
//! Desktop installed; none of Claude's artwork ships with this program. If no icon file can be
//! found, a simple figure drawn here stands in for it.
//!
//! The icons go in your icon theme (`~/.local/share/icons/hicolor`) so that every desktop finds them
//! by name. The name includes the color, so a color change gives a new name that no desktop has an
//! old picture of.

use crate::config::Profile;
use crate::paths;
use image::{Rgba, RgbaImage};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The user's own hicolor icon theme folder.
pub fn theme_dir() -> PathBuf {
    paths::data_home().join("icons/hicolor")
}

/// Where 2.0.0 test builds kept the icons. Removed when found.
fn old_dir() -> PathBuf {
    paths::data_home().join(paths::APP_ID).join("icons")
}

const SIZE: u32 = 256;

fn png_dir() -> PathBuf {
    theme_dir().join(format!("{SIZE}x{SIZE}/apps"))
}

fn svg_dir() -> PathBuf {
    theme_dir().join("scalable/apps")
}

fn name_prefix(profile_id: &str) -> String {
    format!("{}-{profile_id}-", paths::APP_ID)
}

/// Whether menu entries should name icons by file path rather than by name. KDE Plasma reads the
/// icon theme once at login and keeps it, so it can't find an icon added later by name until you log
/// out. Other desktops (notably Xfce's panel) don't accept file paths, and look icons up fresh.
pub fn use_paths() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').any(|d| d.eq_ignore_ascii_case("KDE"))
}

pub fn parse_color(hex: &str) -> Option<[u8; 3]> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([p(0)?, p(2)?, p(4)?])
}

fn data_dirs() -> Vec<PathBuf> {
    let mut v = vec![paths::data_home()];
    let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty());
    v.extend(
        sys.as_deref().unwrap_or("/usr/local/share:/usr/share").split(':').filter(|s| !s.is_empty()).map(PathBuf::from),
    );
    v.push(paths::data_home().join("flatpak/exports/share"));
    v.push("/var/lib/flatpak/exports/share".into());
    v
}

/// The largest PNG of the named icon (up to 512 px) in the hicolor theme or pixmaps.
pub fn find_png(name: &str) -> Option<PathBuf> {
    if name.starts_with('/') {
        let p = PathBuf::from(name);
        return (p.is_file() && p.extension().is_some_and(|e| e == "png")).then_some(p);
    }
    let bases = data_dirs();
    for size in [512, 256, 192, 128, 96, 64, 48] {
        for b in &bases {
            let p = b.join(format!("icons/hicolor/{size}x{size}/apps/{name}.png"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    bases.iter().map(|b| b.join(format!("pixmaps/{name}.png"))).find(|p| p.is_file())
}

/// Recolor an icon drawn in one main color plus white (as Claude's is): the main color becomes
/// `color`, white stays white, and the shading between them is kept.
pub fn recolor(img: &RgbaImage, color: [u8; 3]) -> RgbaImage {
    // The main color: the most common clearly-colored, opaque shade.
    let mut counts: HashMap<[u8; 3], (u32, [u64; 3])> = HashMap::new();
    for Rgba([r, g, b, a]) in img.pixels().copied() {
        let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
        if a == 255 && hi - lo > 40 {
            let e = counts.entry([r >> 4, g >> 4, b >> 4]).or_default();
            e.0 += 1;
            e.1[0] += r as u64;
            e.1[1] += g as u64;
            e.1[2] += b as u64;
        }
    }
    let Some((n, sum)) = counts.into_values().max_by_key(|(n, _)| *n) else { return img.clone() };
    let base = sum.map(|s| (s / n as u64) as f32);
    // Measure each pixel against the channel where the main color is furthest from white.
    let c = (0..3).max_by(|&a, &b| (255.0 - base[a]).total_cmp(&(255.0 - base[b]))).unwrap();
    let span = (255.0 - base[c]).max(1.0);
    let mut out = img.clone();
    for px in out.pixels_mut() {
        let t = ((255.0 - px[c] as f32) / span).clamp(0.0, 1.4);
        for i in 0..3 {
            px[i] = (255.0 - t * (255.0 - color[i] as f32)).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// A stand-in drawn here: a person on a rounded tile in the profile's color.
pub fn figure_svg(color: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"256\" height=\"256\" viewBox=\"0 0 256 256\">\
         <rect x=\"12\" y=\"12\" width=\"232\" height=\"232\" rx=\"52\" fill=\"{color}\"/>\
         <g fill=\"#fbf3ee\"><circle cx=\"128\" cy=\"100\" r=\"40\"/>\
         <path d=\"M60 212c0-44 30-72 68-72s68 28 68 72z\"/></g></svg>\n"
    )
}

fn modified(p: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).ok()?.modified().ok()
}

/// Remove this profile's generated icons, except `keep`.
pub fn remove(profile_id: &str, keep: Option<&Path>) {
    if remove_files(profile_id, keep) {
        update_cache();
    }
}

fn remove_files(profile_id: &str, keep: Option<&Path>) -> bool {
    let prefix = name_prefix(profile_id);
    let mut gone = false;
    for d in [png_dir(), svg_dir()] {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let ours = name.strip_prefix(&prefix).is_some_and(|rest| rest.len() == 10 && !rest.contains('-'));
            if ours && Some(p.as_path()) != keep && std::fs::remove_file(&p).is_ok() {
                gone = true;
            }
        }
    }
    let old = old_dir();
    if old.is_dir() {
        let _ = std::fs::remove_dir_all(&old);
    }
    gone
}

/// Keep the theme's icon cache, if there is one, in step with the new files. (GTK and Qt ignore a
/// cache older than its folders, but some desktops only check that when they start.)
fn update_cache() {
    let dir = theme_dir();
    if dir.join("icon-theme.cache").exists() && paths::which("gtk-update-icon-cache").is_some() {
        let argv: Vec<String> = ["gtk-update-icon-cache", "-q", "-t", "-f"]
            .iter()
            .map(|s| s.to_string())
            .chain([dir.display().to_string()])
            .collect();
        let _ = crate::process::run(&argv, None, std::time::Duration::from_secs(10));
    }
}

/// This profile's icon, made if needed: its icon name and the file. `None` if the color can't be
/// read or the file can't be written; the caller then uses Claude's own icon.
pub fn profile_icon(profile: &Profile) -> Option<(String, PathBuf)> {
    let rgb = parse_color(&profile.color)?;
    let name = format!("{}{:02x}{:02x}{:02x}", name_prefix(&profile.id), rgb[0], rgb[1], rgb[2]);
    let source = find_png(&crate::claude::desktop_icon_name());
    let mut changed = false;
    let recolored = source.as_ref().and_then(|src| {
        let target = png_dir().join(format!("{name}.png"));
        // Made again when Claude Desktop's own icon changes.
        if target.is_file() && modified(&target) >= modified(src) {
            return Some(target);
        }
        changed = true;
        let img = image::open(src).ok()?.to_rgba8();
        let img = if img.dimensions() == (SIZE, SIZE) {
            img
        } else {
            image::imageops::resize(&img, SIZE, SIZE, image::imageops::FilterType::Lanczos3)
        };
        std::fs::create_dir_all(png_dir()).ok()?;
        recolor(&img, rgb).save(&target).ok()?;
        Some(target)
    });
    let path = match recolored {
        Some(p) => p,
        None => {
            let target = svg_dir().join(format!("{name}.svg"));
            if !target.is_file() {
                changed = true;
                std::fs::create_dir_all(svg_dir()).ok()?;
                std::fs::write(&target, figure_svg(&format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]))).ok()?;
            }
            target
        }
    };
    if remove_files(&profile.id, Some(&path)) || changed {
        update_cache();
    }
    Some((name, path))
}

/// What a menu entry's `Icon=` should say for this profile.
pub fn menu_icon(profile: &Profile) -> String {
    match profile_icon(profile) {
        Some((_, path)) if use_paths() => path.display().to_string(),
        Some((name, _)) => name,
        None => crate::claude::desktop_icon_name(),
    }
}

/// The profile's recolored icon as pixels, for X11 window icons. `None` when Claude's icon is only
/// available as SVG (or not at all).
pub fn profile_pixels(profile: &Profile) -> Option<RgbaImage> {
    let (_, path) = profile_icon(profile)?;
    if path.extension().is_some_and(|e| e == "png") { image::open(path).ok().map(|i| i.to_rgba8()) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        assert_eq!(parse_color("#c96442"), Some([0xc9, 0x64, 0x42]));
        assert_eq!(parse_color("c96442"), None);
        assert_eq!(parse_color("#c9644"), None);
    }

    #[test]
    fn recolor_keeps_white_and_moves_the_main_color() {
        let mut img = RgbaImage::from_pixel(8, 8, Rgba([0xd9, 0x77, 0x57, 255]));
        img.put_pixel(0, 0, Rgba([255, 255, 255, 255]));
        img.put_pixel(1, 0, Rgba([0xd9, 0x77, 0x57, 0]));
        let out = recolor(&img, [0x6b, 0x72, 0x80]);
        assert_eq!(out.get_pixel(3, 3), &Rgba([0x6b, 0x72, 0x80, 255]));
        assert_eq!(out.get_pixel(0, 0), &Rgba([255, 255, 255, 255]));
        assert_eq!(out.get_pixel(1, 0)[3], 0);
    }

    #[test]
    fn figure_is_svg() {
        let s = figure_svg("#3b6fb6");
        assert!(s.starts_with("<svg") && s.contains("#3b6fb6") && s.contains("<circle"));
    }
}
