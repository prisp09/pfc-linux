// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! PFC: run several Claude Code (CLI), Claude Desktop and VS Code accounts side by
//! side on Linux.
//!
//! Each profile can have its own Claude Code config folder (CLAUDE_CONFIG_DIR), its own Claude
//! Desktop data folder (--user-data-dir), and its own VS Code window. Not affiliated with
//! Anthropic. Uses only documented environment variables and standard Electron flags; your
//! normal Claude setup is never modified.

#![allow(clippy::type_complexity)]

pub mod claude;
pub mod config;
pub mod desktop;
pub mod doctor;
pub mod gui;
pub mod icons;
pub mod integrations;
pub mod jsonc;
pub mod kde;
pub mod migrate;
pub mod paths;
pub mod process;
pub mod quote;
pub mod terminal;
pub mod vscode;
