//! Styled stderr output. (Ported from the confit CLI.)

use colored::Colorize;

pub fn success(msg: &str) {
    eprintln!("{}", format!("✓ {msg}").green());
}

pub fn progress(msg: &str) {
    eprintln!("{}", format!("ℹ {msg}").blue());
}

pub fn failure(msg: &str) {
    eprintln!("{}", format!("✗ {msg}").red());
}

pub fn print_error(err: &dyn std::error::Error) {
    failure(&err.to_string());
    let mut source = err.source();
    while let Some(cause) = source {
        eprintln!("  {} {}", "caused by:".dimmed(), cause);
        source = cause.source();
    }
}
