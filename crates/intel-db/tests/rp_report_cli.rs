//! `rp-report` CLI 契约测试（不依赖数据库的部分）。
//!
//! 只锁三件事：帮助/用法退出码、缺 DSN 时**不回退**隐式默认库、畸形参数
//! 在连库前就被拒。前两条是这条链最容易悄悄退化的地方——一旦 `RP_PG_DSN`
//! 缺失时回退到 127.0.0.1:5432，报告台账就会从一台谁也没指定的库读出来，
//! 而界面看上去仍然「有数据」。第三条决定操作者拿到的是「你的参数错了」
//! 还是「数据库连不上」。

use std::process::Command;

fn binary() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_rp-report"))
}

fn run(args: &[&str], dsn: Option<&str>) -> (i32, String, String) {
    let mut command = Command::new(binary());
    command.args(args);
    command.env_remove("RP_DB_PATH");
    match dsn {
        Some(value) => command.env("RP_PG_DSN", value),
        None => command.env_remove("RP_PG_DSN"),
    };
    let output = command.output().expect("rp-report must be runnable");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

#[test]
fn help_exits_zero_and_lists_report_commands() {
    let (code, stdout, _) = run(&["--help"], None);
    assert_eq!(code, 0, "--help 必须 exit 0");
    for verb in ["list", "show", "tasks", "generate", "evaluate"] {
        assert!(stdout.contains(verb), "帮助文本应列出 {verb}");
    }
    assert!(
        stdout.contains("RP_PG_DSN"),
        "帮助文本应说明运行配置，否则操作者不知道连的是哪个库"
    );
}

#[test]
fn malformed_plan_id_is_rejected_before_database_access() {
    let (code, stdout, _) = run(&["generate", "--plan", "vp-"], None);
    assert_eq!(code, 1);
    assert!(stdout.contains("bad_plan_id"), "got {stdout}");
}

#[test]
fn generation_requires_an_explicit_operations_database_before_pg_connect() {
    let (code, stdout, _) = run(
        &["generate", "--plan", "vp-test-1"],
        Some("postgres://u:p@127.0.0.1:1/absent"),
    );
    assert_eq!(code, 1);
    assert!(
        stdout.contains("db_path_missing"),
        "RP_DB_PATH must be checked before PG connect, got {stdout}"
    );
    assert!(!stdout.contains("pg_connect_failed"));
}

#[test]
fn usage_errors_exit_two() {
    let (code, _, stderr) = run(&[], None);
    assert_eq!(code, 2, "无参数必须 exit 2");
    assert!(stderr.contains("usage: rp-report"));
}

#[test]
fn unknown_command_is_a_usage_error() {
    let (code, _, stderr) = run(&["nonsense"], None);
    assert_eq!(code, 2);
    assert!(stderr.contains("unknown command"));
}

#[test]
fn database_commands_refuse_to_guess_a_dsn() {
    for args in [
        vec!["list"],
        vec!["tasks"],
        vec!["show", "--report", "rep-abc"],
        vec!["evaluate", "--report", "rep-abc"],
    ] {
        let (code, stdout, _) = run(&args, None);
        assert_eq!(code, 1, "{args:?} 缺 DSN 必须 exit 1");
        assert!(
            stdout.contains("pg_dsn_missing"),
            "{args:?} 应报 pg_dsn_missing，得到 {stdout}"
        );
    }
}

#[test]
fn a_malformed_report_id_is_rejected_before_any_connection() {
    // 指向一个不可达端口：若实现先连库，会卡满超时再报连接失败。
    let (code, stdout, _) = run(
        &["show", "--report", "bogus"],
        Some("postgres://u:p@127.0.0.1:1/absent"),
    );
    assert_eq!(code, 1);
    assert!(
        stdout.contains("bad_report_id"),
        "应报 bad_report_id，得到 {stdout}"
    );
    assert!(
        !stdout.contains("pg_connect_failed"),
        "畸形参数必须在连库之前被拒"
    );
}

#[test]
fn malformed_evaluation_report_id_is_rejected_before_any_connection() {
    let (code, stdout, _) = run(
        &["evaluate", "--report", "rep-../bad"],
        Some("postgres://u:p@127.0.0.1:1/absent"),
    );
    assert_eq!(code, 1);
    assert!(stdout.contains("bad_report_id"), "got {stdout}");
    assert!(!stdout.contains("pg_connect_failed"));
}

#[test]
fn a_malformed_limit_is_rejected_before_any_connection() {
    for raw in ["0", "501", "-1", "abc"] {
        let (code, stdout, _) = run(
            &["list", "--limit", raw],
            Some("postgres://u:p@127.0.0.1:1/absent"),
        );
        assert_eq!(code, 1, "--limit {raw} 必须被拒");
        assert!(
            stdout.contains("bad_limit"),
            "--limit {raw} 应报 bad_limit，得到 {stdout}"
        );
    }
}

#[test]
fn a_flag_without_a_value_is_a_usage_error() {
    let (code, _, stderr) = run(&["list", "--limit"], None);
    assert_eq!(code, 2);
    assert!(stderr.contains("usage: rp-report"));
}
