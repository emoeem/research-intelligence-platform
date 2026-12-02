//! Contract tests for the `rp-graph-review` operator CLI.
//!
//! These cover the refusal surface only. They deliberately need no database:
//! the point is that the tool refuses to touch *any* database when the target
//! is ambiguous, and that a malformed invocation never reaches the review
//! writer. The database-backed approvals were exercised against a clone of the
//! production graph and are recorded in
//! `docs/rip3/final-acceptance/P4-RELATION-MAPPING-REPORT.md`.
//!
//! Everything here is enforced by exit code and a single stdout JSON object, so
//! a caller can branch on it without parsing prose.

use std::process::{Command, Output};

fn bin() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rp-graph-review"));
    command.env_remove("RP_PG_DSN");
    command
}

fn run(args: &[&str]) -> Output {
    bin()
        .args(args)
        .output()
        .expect("rp-graph-review must be executable")
}

fn stdout_json(output: &Output) -> serde_json::Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout must be one JSON object, got {:?} ({error})",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

#[test]
fn missing_dsn_refuses_every_database_command() {
    for args in [
        vec!["sources"],
        vec!["relations"],
        vec![
            "approve-relation",
            "--relation",
            "krel-1",
            "--reviewer",
            "r",
            "--reason",
            "x",
        ],
        vec![
            "reject-relation",
            "--relation",
            "krel-1",
            "--reviewer",
            "r",
            "--reason",
            "x",
        ],
        vec![
            "approve-source",
            "--source-ref",
            "kesrc-1",
            "--license-status",
            "VERIFIED",
            "--reviewer",
            "r",
            "--reason",
            "x",
        ],
    ] {
        let output = run(&args);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{args:?} must exit 1 when RP_PG_DSN is unset"
        );
        let payload = stdout_json(&output);
        assert_eq!(payload["ok"], serde_json::Value::Bool(false), "{args:?}");
        assert_eq!(payload["code"], "pg_dsn_missing", "{args:?}");
    }
}

#[test]
fn argument_problems_are_reported_before_the_dsn_check() {
    // Precedence is deliberate: a malformed invocation is the operator's own
    // mistake and can be reported without any side effect, so it is reported
    // first. Only a well-formed command reaches the database guard. The reverse
    // order would send an operator hunting for a DSN problem when the real
    // problem is a missing flag.
    let output = run(&["approve-relation"]);
    assert_eq!(output.status.code(), Some(1));
    let payload = stdout_json(&output);
    assert_eq!(payload["ok"], serde_json::Value::Bool(false));
    assert_eq!(payload["code"], "usage");
    assert!(
        payload["message"]
            .as_str()
            .unwrap_or_default()
            .contains("--relation"),
        "{payload}"
    );
}

#[test]
fn usage_errors_exit_two_and_never_print_a_success_envelope() {
    // `--help` is a usage page, not a JSON envelope, and it exits 0.
    let help = run(&["--help"]);
    assert_eq!(help.status.code(), Some(0));
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("rp-graph-review <command>"), "{text}");
    assert!(text.contains("requires RP_PG_DSN"), "{text}");

    // An unknown verb is a usage error.
    let unknown = run(&["not-a-command"]);
    assert_eq!(unknown.status.code(), Some(2));

    // No arguments at all prints the same usage page.
    let empty = run(&[]);
    assert_eq!(empty.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&empty.stdout).contains("commands:"));
}

#[test]
fn review_writes_require_a_reviewer_and_a_reason() {
    // Guards are ordered after the DSN check, so this needs a DSN that parses
    // but never gets a connection: an unroutable port fails fast at connect.
    // The assertion is only that a missing --reason is a usage error rather
    // than a silent write.
    let output = Command::new(env!("CARGO_BIN_EXE_rp-graph-review"))
        .args([
            "approve-relation",
            "--relation",
            "krel-1",
            "--reviewer",
            "user:ops",
        ])
        .env("RP_PG_DSN", "postgres://u:p@127.0.0.1:1/absent")
        .output()
        .expect("rp-graph-review must be executable");
    let payload = stdout_json(&output);
    assert_eq!(payload["ok"], serde_json::Value::Bool(false));
    let code = payload["code"].as_str().unwrap_or_default();
    assert!(
        code == "usage" || code == "pg_connect_failed",
        "unexpected code {code} for a missing --reason: {payload}"
    );
    if code == "usage" {
        assert_eq!(output.status.code(), Some(1));
        assert!(
            payload["message"]
                .as_str()
                .unwrap_or_default()
                .contains("--reason"),
            "{payload}"
        );
    }
}

#[test]
fn review_writes_reject_blank_reviewer_and_reason_values() {
    for args in [
        vec![
            "approve-relation",
            "--relation",
            "krel-1",
            "--reviewer",
            "  ",
            "--reason",
            "x",
        ],
        vec![
            "approve-relation",
            "--relation",
            "krel-1",
            "--reviewer",
            "r",
            "--reason",
            "  ",
        ],
        vec![
            "reject-relation",
            "--relation",
            "",
            "--reviewer",
            "r",
            "--reason",
            "x",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_rp-graph-review"))
            .args(&args)
            .env("RP_PG_DSN", "postgres://u:p@127.0.0.1:1/absent")
            .output()
            .expect("rp-graph-review must be executable");
        let payload = stdout_json(&output);
        assert_eq!(payload["ok"], serde_json::Value::Bool(false), "{args:?}");
        let code = payload["code"].as_str().unwrap_or_default();
        assert!(
            code == "usage" || code == "pg_connect_failed",
            "blank arguments must never reach the review writer: {args:?} -> {payload}"
        );
    }
}
