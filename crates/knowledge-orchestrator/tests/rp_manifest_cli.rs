//! `rp-manifest` CLI 契约测试（不依赖数据库的部分）。
//!
//! 这里只锁「拒绝面」与「不回退到隐式默认」两件事，因为它们是这条链最容易
//! 被悄悄破坏的地方：一旦 `RP_PG_DSN` 缺失时回退到 `127.0.0.1:5432`，Manifest
//! 就会被写进一个谁也没指定过的库，而整条可复现链看上去仍然「跑通了」。

use std::process::Command;

fn binary() -> std::path::PathBuf {
    // CARGO_BIN_EXE_<name> 由 cargo 注入，指向本包对应 bin 的构建产物。
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_rp-manifest"))
}

fn run(args: &[&str], dsn: Option<&str>) -> (i32, String, String) {
    let mut command = Command::new(binary());
    command.args(args);
    match dsn {
        Some(value) => command.env("RP_PG_DSN", value),
        None => command.env_remove("RP_PG_DSN"),
    };
    let output = command.output().expect("rp-manifest must be runnable");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

#[test]
fn help_exits_zero_and_never_touches_a_database() {
    let (code, stdout, _) = run(&["--help"], None);
    assert_eq!(code, 0, "--help 必须 exit 0");
    assert!(stdout.contains("rp-manifest"), "stdout 应说明自身身份");
    assert!(
        stdout.contains("NOT_EXECUTED") || stdout.contains("capture"),
        "帮助文本应提到子命令面"
    );
}

#[test]
fn usage_errors_exit_two() {
    let (code, _, stderr) = run(&[], None);
    assert_eq!(code, 2, "无参数必须 exit 2");
    assert!(stderr.contains("usage: rp-manifest"));
}

#[test]
fn database_commands_refuse_to_guess_a_dsn() {
    for args in [
        vec!["plan", "--sha", &"a".repeat(64) as &str],
        vec!["show", "--sha", &"a".repeat(64) as &str],
        vec![
            "record",
            "--sha",
            &"a".repeat(64) as &str,
            "--by",
            "user:test",
            "--mode",
            "recorded-only",
            "--outcome",
            "DIFFERENT",
            "--note",
            "note",
        ],
    ] {
        let (code, stdout, _) = run(&args, None);
        assert_eq!(code, 1, "缺 DSN 必须 exit 1，args={args:?}");
        assert!(
            stdout.contains("pg_dsn_missing"),
            "必须点明 pg_dsn_missing（不得回退到 127.0.0.1:5432），stdout={stdout}"
        );
    }
}

#[test]
fn capture_refuses_to_guess_a_dsn_before_touching_any_table() {
    let (code, stdout, _) = run(
        &[
            "capture",
            "--run-id",
            "run-x",
            "--captured-at",
            "2026-12-01T00:00:00Z",
            "--mode",
            "host",
            "--task",
            "task-x",
        ],
        None,
    );
    assert_eq!(code, 1);
    assert!(stdout.contains("pg_dsn_missing"));
}

#[test]
fn empty_dsn_is_treated_as_missing() {
    let (code, stdout, _) = run(&["plan", "--sha", &"a".repeat(64)], Some("   "));
    assert_eq!(code, 1);
    assert!(stdout.contains("pg_dsn_missing"), "空白 DSN 不得被当成合法");
}

#[test]
fn malformed_digest_is_rejected_without_a_connect_attempt() {
    // 指向一个必然连不上的地址：若实现先查摘要再连接，我们会拿到 digest 错误
    // 而不是 connect 错误。这条断言防止「先连库再校验」的退化。
    let (code, stdout, _) = run(
        &["show", "--sha", "not-a-digest"],
        Some("postgres://u:p@127.0.0.1:1/absent"),
    );
    assert_eq!(code, 1);
    assert!(
        stdout.contains("manifest_sha256_invalid"),
        "畸形摘要应在连库之前被拒（否则会先付一次连接超时），stdout={stdout}"
    );
    assert!(
        stdout.contains("64 lowercase hex"),
        "错误信息应说明摘要格式，stdout={stdout}"
    );
}

#[test]
fn diff_is_pure_and_symmetric() {
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let (code, stdout, _) = run(&["diff", "--baseline", &a, "--candidate", &a], None);
    assert_eq!(code, 0);
    assert!(stdout.contains("\"identical\":true"), "同摘要必须判一致");
    let (code, stdout, _) = run(&["diff", "--baseline", &a, "--candidate", &b], None);
    assert_eq!(code, 0);
    assert!(stdout.contains("\"identical\":false"), "异摘要必须判不一致");
    assert!(
        stdout.contains(&a) && stdout.contains(&b),
        "两侧摘要都要出现在结论里"
    );
}
