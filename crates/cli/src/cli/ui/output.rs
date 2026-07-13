//! Status lines and error chains on stderr. Symbol + color under normal
//! output; bare text under `--plain`.

use colored::Colorize;

use super::{dim, is_plain};

const SYM_OK: &str = "✓";
const SYM_ARROW: &str = "→";
const SYM_FAIL: &str = "✗";

/// `✓ message` — an action completed.
pub fn success(msg: &str) {
    if is_plain() {
        eprintln!("{msg}");
    } else {
        eprintln!("{} {msg}", SYM_OK.green());
    }
}

/// `→ message` — an action in flight.
pub fn progress(msg: &str) {
    if is_plain() {
        eprintln!("{msg}");
    } else {
        eprintln!("{} {msg}", SYM_ARROW.cyan());
    }
}

/// `✗ message` — a failure line (used by [`print_error`]).
fn failure(msg: &str) {
    if is_plain() {
        eprintln!("{msg}");
    } else {
        eprintln!("{} {msg}", SYM_FAIL.red());
    }
}

/// Print an error and its `source()` chain, one indented cause per line.
pub fn print_error(e: &dyn std::error::Error) {
    failure(&e.to_string());
    let mut source = e.source();
    while let Some(cause) = source {
        eprintln!("  {} {cause}", dim("caused by:"));
        source = cause.source();
    }
}
