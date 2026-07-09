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
fn help_lists_command_groups() {
    pack()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("auth"))
        .stdout(predicate::str::contains("fs"))
        .stdout(predicate::str::contains("tags"))
        .stdout(predicate::str::contains("search"));
}

#[test]
fn fs_group_lists_subcommands() {
    pack()
        .args(["fs", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("cat"))
        .stdout(predicate::str::contains("find-by-tags"));
}

#[test]
fn cat_requires_a_path() {
    pack()
        .args(["fs", "cat"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("<PATH>"));
}

#[test]
fn typed_command_without_server_reports_transport_error() {
    // Port 1 refuses fast — proves the typed request is built and dispatched,
    // and the transport error renders, without needing a live server.
    pack()
        .args(["--endpoint", "http://127.0.0.1:1/", "fs", "cat", "/x.md"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("request failed"));
}
