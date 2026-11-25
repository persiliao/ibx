//! Dependency-free, colorized logging that mirrors the original `ibx` shell helper.
//!
//! Logging convention (same as the bash version):
//! - `DEBUG`  -> stdout, only when `--verbose` is set
//! - `INFO`   -> stdout
//! - `TIP`    -> stdout (cyan)
//! - `WARN`   -> stderr (yellow)
//! - `ERROR`  -> stderr (red)
//! - `SUCCESS`-> stdout (green)
//!
//! Colors are emitted only when output is a terminal (mirrors the previous
//! `colored` behaviour), falling back to plain `[LABEL]` text when piped.

use std::io::IsTerminal;
use std::sync::atomic::{AtomicBool, Ordering};

static DEBUG_ENABLED: AtomicBool = AtomicBool::new(false);

/// Enable or disable debug-level logging globally.
pub fn set_debug(enabled: bool) {
    DEBUG_ENABLED.store(enabled, Ordering::SeqCst);
}

/// Whether to colorize, based on whether either output stream is a terminal.
fn use_color() -> bool {
    std::io::stdout().is_terminal() || std::io::stderr().is_terminal()
}

/// Build a `[LABEL]` stamp, optionally wrapped in bold + SGR color codes.
fn stamp(label: &str, sgr: &str) -> String {
    if use_color() {
        format!("\x1b[{}m[{}]\x1b[0m", sgr, label)
    } else {
        format!("[{}]", label)
    }
}

pub fn debug(msg: &str) {
    if DEBUG_ENABLED.load(Ordering::SeqCst) {
        println!("{} {}", stamp("DEBUG", "1;90"), msg);
    }
}

pub fn info(msg: &str) {
    println!("{} {}", stamp("INFO", "1;34"), msg);
}

pub fn success(msg: &str) {
    println!("{} {}", stamp("SUCCESS", "1;32"), msg);
}

/// Warning-level message printed to stderr (maps to shell `WARN`).
pub fn warn(msg: &str) {
    eprintln!("{} {}", stamp("WARN", "1;33"), msg);
}

/// Informational tip printed to stdout (maps to shell `TIP`/`warning`).
pub fn tip(msg: &str) {
    println!("{} {}", stamp("TIP", "1;36"), msg);
}

/// Alias kept for source-compatibility with the shell helper's `log::warning`.
pub fn warning(msg: &str) {
    tip(msg);
}

/// Return `msg` in bold yellow: used for an effective value that differs from
/// what the config file says.
pub fn emphasize(msg: &str) -> String {
    paint(msg, "1;33")
}

/// Return `msg` dimmed, for the secondary column of a table.
pub fn dim(msg: &str) -> String {
    paint(msg, "90")
}

/// Wrap `msg` in an SGR sequence, but only when colors are on: the caller pads
/// the plain text first, so the alignment of a table survives either way.
fn paint(msg: &str, sgr: &str) -> String {
    if use_color() {
        format!("\x1b[{}m{}\x1b[0m", sgr, msg)
    } else {
        msg.to_string()
    }
}

pub fn error(msg: &str) {
    eprintln!("{} {}", stamp("ERROR", "1;31"), msg);
}
