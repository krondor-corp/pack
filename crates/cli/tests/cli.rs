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

/// `--version` is what people (and install scripts) try first.
#[test]
fn version_flag_prints() {
    pack()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::starts_with("pack "))
        .stdout(predicate::str::contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn help_lists_command_groups() {
    pack()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("auth"))
        .stdout(predicate::str::contains("doc"))
        .stdout(predicate::str::contains("tags"))
        .stdout(predicate::str::contains("search"));
}

#[test]
fn doc_group_lists_subcommands() {
    pack()
        .args(["doc", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("get"))
        .stdout(predicate::str::contains("patch"))
        .stdout(predicate::str::contains("section"));
}

#[test]
fn get_requires_a_document() {
    pack()
        .args(["doc", "get"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("<DOCUMENT>"));
}

#[test]
fn typed_command_without_server_reports_transport_error() {
    // Port 1 refuses fast — proves the typed request is built and dispatched,
    // and the transport error renders, without needing a live server.
    pack()
        .args(["--endpoint", "http://127.0.0.1:1/", "doc", "get", "/x.md"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("request failed"));
}

#[test]
fn prompt_hook_never_fails_the_agent() {
    // Unreachable server, and then an event it cannot read: either way the
    // prompt must go through, so exit 0 with nothing printed.
    for stdin in [
        r#"{"prompt":"how do we roll back a bad deploy?"}"#,
        "not an event",
    ] {
        pack()
            .args(["--endpoint", "http://127.0.0.1:1/", "hook", "prompt"])
            .write_stdin(stdin)
            .assert()
            .success()
            .stdout(predicate::str::is_empty());
    }
}

#[test]
fn agent_install_merges_into_existing_settings_and_uninstall_restores_them() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    let original = r#"{
  "model": "opus",
  "hooks": {
    "UserPromptSubmit": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "other-tool hook working",
            "timeout": 5
          }
        ]
      }
    ]
  },
  "theme": "dark"
}
"#;
    std::fs::write(&path, original).expect("write settings");
    let settings = path.to_str().expect("utf-8 path");

    pack()
        .args(["agent", "install", "claude", "--settings", settings])
        .args(["--limit", "3", "--tags", "team:eng"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Installed the Pack prompt hook"));

    let installed: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("json");
    let groups = installed["hooks"]["UserPromptSubmit"]
        .as_array()
        .expect("groups");
    assert_eq!(groups.len(), 2, "{installed}");
    assert_eq!(
        groups[0]["hooks"][0]["command"], "other-tool hook working",
        "the other tool's hook must stay first"
    );
    let ours = groups[1]["hooks"][0]["command"].as_str().expect("command");
    assert!(
        ours.ends_with(" hook prompt --limit 3 --tags team:eng"),
        "{ours}"
    );

    pack()
        .args(["agent", "uninstall", "claude", "--settings", settings])
        .assert()
        .success()
        .stdout(predicate::str::contains("Removed"));
    assert_eq!(std::fs::read_to_string(&path).expect("read"), original);
}

#[test]
fn agent_install_refuses_settings_it_cannot_parse() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    std::fs::write(&path, "{ not json").expect("write settings");

    pack()
        .args(["agent", "install", "claude", "--settings"])
        .arg(&path)
        .assert()
        .failure()
        .stderr(predicate::str::contains("not valid JSON"));
    assert_eq!(std::fs::read_to_string(&path).expect("read"), "{ not json");
}

/// A one-request stand-in for the Pack server: answers the first `/rpc` call
/// with `result` after `delay`, and hands back the request it received.
fn stub_rpc_server(
    result: serde_json::Value,
    delay: std::time::Duration,
) -> (String, std::thread::JoinHandle<String>) {
    use std::io::{Read, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let endpoint = format!("http://{}", listener.local_addr().expect("addr"));
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut request = Vec::new();
        let mut buf = [0u8; 4096];
        // Read the headers, then as much body as Content-Length promises.
        loop {
            let n = stream.read(&mut buf).expect("read");
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&request);
            if let Some(end) = text.find("\r\n\r\n") {
                let length = text
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                    })
                    .unwrap_or(0);
                if request.len() >= end + 4 + length {
                    break;
                }
            }
        }
        std::thread::sleep(delay);
        let body = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "result": result }).to_string();
        // The client may have given up by now; that is the point of one test.
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        String::from_utf8_lossy(&request).into_owned()
    });
    (endpoint, handle)
}

#[test]
fn prompt_hook_searches_pack_and_prints_the_passages() {
    let (endpoint, server) = stub_rpc_server(
        serde_json::json!({
            "query": "q",
            "tags": null,
            "match": "any",
            "hits": [{
                "document_id": "00000000-0000-4000-8000-000000000000",
                "path": "/ops/deploy.md",
                "heading_path": ["Deploys", "Rollback"],
                "content": "Run kamal rollback with the previous version tag.",
                "score": 0.9
            }]
        }),
        std::time::Duration::ZERO,
    );

    pack()
        .args(["--endpoint", &endpoint, "--api-key", "pk_test"])
        .args(["hook", "prompt", "--limit", "3", "--tags", "team:eng"])
        .write_stdin(
            r#"{"session_id":"s","cwd":"/x","prompt":"how do we roll back a bad deploy?"}"#,
        )
        .assert()
        .success()
        .stdout(predicate::str::starts_with("<pack-context>"))
        .stdout(predicate::str::contains(
            "## /ops/deploy.md > Deploys > Rollback\n\nRun kamal rollback",
        ));

    let request = server.join().expect("server thread");
    assert!(request.starts_with("POST /rpc "), "{request}");
    assert!(
        request
            .to_ascii_lowercase()
            .contains("authorization: bearer pk_test"),
        "{request}"
    );
    let body: serde_json::Value =
        serde_json::from_str(request.split("\r\n\r\n").nth(1).expect("body")).expect("json body");
    assert_eq!(body["method"], "search_chunks");
    assert_eq!(body["params"]["query"], "how do we roll back a bad deploy?");
    assert_eq!(body["params"]["limit"], 3);
    assert_eq!(body["params"]["tags"], serde_json::json!(["team:eng"]));
}

#[test]
fn prompt_hook_gives_up_on_a_slow_server() {
    let (endpoint, server) = stub_rpc_server(
        serde_json::json!({ "query": "q", "tags": null, "match": "any", "hits": [] }),
        std::time::Duration::from_secs(3),
    );

    let started = std::time::Instant::now();
    pack()
        .args([
            "--endpoint",
            &endpoint,
            "hook",
            "prompt",
            "--timeout-ms",
            "200",
        ])
        .write_stdin(r#"{"prompt":"how do we roll back a bad deploy?"}"#)
        .assert()
        .success()
        .stdout(predicate::str::is_empty());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "the hook waited {:?}",
        started.elapsed()
    );
    let _ = server.join();
}

/// `--help` names `PACK_API_KEY` but never prints its value — agents read
/// help, and their transcripts are logged.
#[test]
fn help_hides_env_values() {
    for args in [
        &["--help"][..],
        &["agent", "--help"],
        &["agent", "install", "--help"],
        &["doc", "get", "--help"],
    ] {
        pack()
            .args(args)
            .env("PACK_API_KEY", "pk_test_secret")
            .env("PACK_ENDPOINT", "https://endpoint.invalid")
            .assert()
            .success()
            .stdout(predicate::str::contains("[env: PACK_API_KEY]"))
            .stdout(predicate::str::contains("pk_test_secret").not())
            .stdout(predicate::str::contains("endpoint.invalid").not());
    }
}
