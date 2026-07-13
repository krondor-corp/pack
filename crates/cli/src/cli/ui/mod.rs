//! CLI output: status lines on stderr, inline color helpers, and a global
//! plain-mode flag for scriptable output. Split by concern — [`output`]
//! (status lines + error chains) and [`colors`] (inline styling). Data
//! results go to stdout as JSON via `op::Json`; everything here is stderr
//! decoration.

use std::sync::atomic::{AtomicBool, Ordering};

pub mod colors;
pub mod output;

pub use colors::{dim, highlight};
pub use output::{print_error, progress, success};

/// When set (via `--plain`), every helper emits undecorated text — no color,
/// no symbols — so status output is safe to capture in scripts.
static PLAIN: AtomicBool = AtomicBool::new(false);

pub fn set_plain(enabled: bool) {
    PLAIN.store(enabled, Ordering::Relaxed);
}

pub fn is_plain() -> bool {
    PLAIN.load(Ordering::Relaxed)
}
