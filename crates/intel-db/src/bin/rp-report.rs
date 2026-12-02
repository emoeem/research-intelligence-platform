//! rp-report：研究任务 → 报告台账的只读回读面（rip_platform PG）。
//!
//! 存在理由：`intel-db::report_repo` 的 `load_report` / `list_reports_by_task`
//! 此前只被测试与 maintenance 调用，**没有任何 CLI 或 API 能把一份已存的
//! 报告读回来**。报告是 P6 研究链路的终点产物（task → 计划 → 执行 → 证据
//! → 报告），落库了却看不见，等于链路在最后一跳断掉。
//!
//! 本 CLI 只读：不改报告、不重算结论、不把 `report_ir` 当可信正文。它输出
//! 台账摘要，正文由调用方按 `report_id` 单独取——列表带全量 IR 会让 12 份
//! 报告的响应体毫无必要地变成兆级。
//!
//! 运行配置 RP_PG_DSN。exit: ok=0，运行失败=1，用法错误=2。

use intel_db::report_repo::{list_reports_by_task, load_report};
use intel_db::{open_pool, PgConfig};
use serde_json::{json, Value};

fn usage_text() -> &'static str {
    "usage: rp-report <command> [flags]

commands:
  list [--task TASK_ID] [--limit N] [--workspace WS]
       列出报告台账（不 task 时按创建时间倒序跨任务；不携带 report_ir）。
  show --report REPORT_ID
       读单份报告（含 report_ir 与 format_exports 导出台账）。
  tasks [--limit N]
       列研究任务台账（report_count / latest_report_id / workspace）。

要求 RP_PG_DSN：报告在显式命名的图库里，不猜 127.0.0.1:5432 上的某个库。
所有子命令只读：不改报告、不重算结论、不把 report_ir 当可信正文。

exit: success=0, operational failure=1, usage error=2
help: rp-report --help"
}

fn usage() -> ! {
    eprintln!("{}", usage_text());
    std::process::exit(2);
}

fn help_only() -> ! {
    println!("{}", usage_text());
    std::process::exit(0);
}

struct Args {
    command: String,
    flags: std::collections::HashMap<String, String>,
}

fn parse_args() -> Args {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.iter().any(|arg| arg == "--help" || arg == "-h") {
        help_only();
    }
    let Some(command) = argv.first() else { usage() };
    let mut flags = std::collections::HashMap::new();
    let mut i = 1;
    while i < argv.len() {
        let flag = argv[i].as_str();
        if !flag.starts_with("--") {
            usage();
        }
        let Some(value) = argv.get(i + 1) else {
            usage()
        };
        if value.starts_with("--") {
            usage();
        }
        if flags.insert(flag.to_string(), value.to_string()).is_some() {
            usage();
        }
        i += 2;
    }
    Args {
        command: command.clone(),
        flags,
    }
}

fn die(code: &str, message: &str) -> ! {
    println!("{}", json!({"ok": false, "code": code, "message": message}));
    std::process::exit(1);
}

fn opt(args: &Args, name: &str) -> Option<String> {
    args.flags.get(name).cloned()
}

/// 分页上限：报告台账是运维读面，500 足够覆盖一次审计；超出截断并如实回报。
fn limit_of(args: &Args, default: u32) -> u32 {
    match opt(args, "--limit") {
        None => default,
        Some(raw) => match raw.trim().parse::<u32>() {
            Ok(value) if (1..=500).contains(&value) => value,
            _ => die(
                "bad_limit",
                &format!("--limit must be an integer in 1..=500, got {raw:?}"),
            ),
        },
    }
}

/// 台账摘要：只挑审阅需要的字段，不把 report_ir 塞进列表。
fn summary(report: &intel_db::report_repo::StoredReport) -> Value {
    let ir = &report.report_ir;
    let findings = ir
        .get("findings")
        .and_then(Value::as_array)
        .map(|items| items.len() as u64);
    json!({
        "report_id": report.report_id,
        "task_id": report.task_id,
        "created_at": report.created_at,
        "title": ir.get("title").cloned().unwrap_or(Value::Null),
        "tag": ir.get("tag").cloned().unwrap_or(Value::Null),
        "schema": ir.get("schema").cloned().unwrap_or(Value::Null),
        "finding_count": findings,
        "format_exports": report.format_exports.as_object().map(|map| map.keys().cloned().collect::<Vec<_>>()).unwrap_or_default(),
    })
}

fn open() -> intel_db::PgPool {
    // 无隐式默认：缺 DSN 就停，避免把「这台机器 5432 上的某个库」当成正式库读。
    if std::env::var("RP_PG_DSN")
        .map(|value| value.trim().is_empty())
        .unwrap_or(true)
    {
        die(
            "pg_dsn_missing",
            "RP_PG_DSN is required: reports live in an explicitly named graph database",
        );
    }
    open_pool(&PgConfig::default()).unwrap_or_else(|error| {
        die(
            "pg_connect_failed",
            &format!("cannot open the report database: {error}"),
        )
    })
}

fn main() {
    let args = parse_args();
    match args.command.as_str() {
        "list" => {
            let limit = limit_of(&args, 50);
            let pool = open();
            let mut conn = match pool.get() {
                Ok(conn) => conn,
                Err(error) => die("pg_connect_failed", &error.to_string()),
            };
            match opt(&args, "--task") {
                Some(task_id) => {
                    let rows = match list_reports_by_task(&pool, &task_id) {
                        Ok(rows) => rows,
                        Err(error) => die("report_list_failed", &error.to_string()),
                    };
                    let total = rows.len();
                    let items: Vec<Value> = rows.iter().take(limit as usize).map(summary).collect();
                    println!(
                        "{}",
                        json!({"ok": true, "command": "list", "task_id": task_id,
                               "total": total, "returned": items.len(), "limit": limit,
                               "items": items})
                    );
                }
                None => {
                    let workspace = opt(&args, "--workspace");
                    // 跨任务列表走一条聚合查询：report_repo 只有按 task 的读面，
                    // 运维要的是「最近落了哪些报告」，先知道 task 才能读等于不会用。
                    // 摘要只在 SQL 侧取，不把 report_ir 整块拉进内存。
                    match conn.query(
                        "SELECT r.report_id, r.task_id, r.created_at::text, \
                                r.report_ir->>'title', r.report_ir->>'tag', r.report_ir->>'schema', \
                                jsonb_array_length(COALESCE(r.report_ir->'findings', '[]'::jsonb)), \
                                COALESCE((SELECT array_agg(k ORDER BY k) \
                                          FROM jsonb_object_keys(r.format_exports) AS k), '{}') \
                         FROM reports r \
                         WHERE ($1::text IS NULL OR EXISTS ( \
                                 SELECT 1 FROM research_tasks t \
                                 WHERE t.task_id = r.task_id AND t.workspace_id = $1)) \
                         ORDER BY r.created_at DESC, r.report_id DESC LIMIT $2",
                        &[&workspace, &(limit as i64)],
                    ) {
                        Ok(rows) => {
                            let items: Vec<Value> = rows
                                .iter()
                                .map(|row| {
                                    json!({
                                        "report_id": row.get::<_, String>(0),
                                        "task_id": row.get::<_, String>(1),
                                        "created_at": row.get::<_, String>(2),
                                        "title": row.get::<_, Option<String>>(3),
                                        "tag": row.get::<_, Option<String>>(4),
                                        "schema": row.get::<_, Option<String>>(5),
                                        "finding_count": row.get::<_, Option<i32>>(6),
                                        "format_exports": row
                                            .get::<_, Option<Vec<String>>>(7)
                                            .unwrap_or_default(),
                                    })
                                })
                                .collect();
                            println!(
                                "{}",
                                json!({"ok": true, "command": "list",
                                       "workspace_id": workspace,
                                       "returned": items.len(), "limit": limit,
                                       "items": items})
                            );
                        }
                        Err(error) => die("report_list_failed", &error.to_string()),
                    }
                }
            }
        }
        "show" => {
            let report_id = opt(&args, "--report").unwrap_or_else(|| usage());
            if !report_id.starts_with("rep-") {
                die(
                    "bad_report_id",
                    &format!("report ids start with rep-, got {report_id:?}"),
                );
            }
            let pool = open();
            match load_report(&pool, &report_id) {
                Ok(Some(report)) => {
                    println!(
                        "{}",
                        json!({"ok": true, "command": "show",
                               "report_id": report.report_id,
                               "task_id": report.task_id,
                               "created_at": report.created_at,
                               "format_exports": report.format_exports,
                               "report_ir": report.report_ir})
                    );
                }
                Ok(None) => die("report_not_found", &report_id),
                Err(error) => die("report_read_failed", &error.to_string()),
            }
        }
        "tasks" => {
            let limit = limit_of(&args, 50);
            let pool = open();
            let mut conn = match pool.get() {
                Ok(conn) => conn,
                Err(error) => die("pg_connect_failed", &error.to_string()),
            };
            match conn.query(
                "SELECT task_id, workspace_id, report_count, latest_report_id, \
                        first_seen_at::text, last_seen_at::text \
                 FROM research_tasks ORDER BY last_seen_at DESC, task_id DESC LIMIT $1",
                &[&(limit as i64)],
            ) {
                Ok(rows) => {
                    let items: Vec<Value> = rows
                        .iter()
                        .map(|row| {
                            json!({
                                "task_id": row.get::<_, String>(0),
                                "workspace_id": row.get::<_, String>(1),
                                "report_count": row.get::<_, i64>(2),
                                "latest_report_id": row.get::<_, Option<String>>(3),
                                "first_seen_at": row.get::<_, String>(4),
                                "last_seen_at": row.get::<_, String>(5),
                            })
                        })
                        .collect();
                    println!(
                        "{}",
                        json!({"ok": true, "command": "tasks", "returned": items.len(),
                               "limit": limit, "items": items})
                    );
                }
                Err(error) => die("task_list_failed", &error.to_string()),
            }
        }
        other => {
            eprintln!("unknown command {other:?}");
            usage();
        }
    }
}
