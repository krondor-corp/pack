//! Smoke tests for the `pack` CLI — no server required. They exercise arg
//! parsing, dispatch, and the error-rendering paths.

use assert_cmd::Command;
use predicates::prelude::*;

fn pack() -> Command {
    Command::cargo_bin("pack").expect("pack binary")
}

#[test]
fn version_prints() {
    pack()
        .arg("version")
        .assert()
        .success()
        .stdout(predicate::str::starts_with("pack "));
}

#[test]
fn help_lists_first_class_commands() {
    pack()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("ping"))
        .stdout(predicate::str::contains("cat"))
        .stdout(predicate::str::contains("search"))
        .stdout(predicate::str::contains("set-tags"))
        .stdout(predicate::str::contains("login"));
}

#[test]
fn cat_requires_a_path() {
    pack()
        .arg("cat")
        .assert()
        .failure()
        .stderr(predicate::str::contains("<PATH>"));
}

#[test]
fn typed_command_without_server_reports_transport_error() {
    // Port 1 refuses fast — proves the typed request is built and dispatched,
    // and the transport error renders, without needing a live server.
    pack()
        .args(["--endpoint", "http://127.0.0.1:1/", "cat", "/x.md"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("request failed"));
}
