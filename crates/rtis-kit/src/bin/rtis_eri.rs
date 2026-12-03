//! `rtis-eri`：ERI 统一 Resolve 网关 CLI（原 `eri_adapter.py`）。
//!
//! 契约：`rtis-eri bridge-gate --task-file <json> [--mode auto|rp|legacy]`，
//! stdout 输出一行 JSON（`external_resource_review` + `adapter` 信封）。
//!
//! 与原实现的唯一接口差异是**程序名**：`rtis_mcp.mjs` / `shadow_compare.py`
//! 里写死的是 `python3 -I <path>/eri_adapter.py`，切换时改成直接执行本二进制。

use std::process::ExitCode;

use rtis_kit::eri::{bridge_gate, error_review};

const USAGE: &str = "用法: rtis-eri bridge-gate --task-file <json> [--mode auto|rp|legacy]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        println!("{USAGE}");
        return ExitCode::from(if args.is_empty() { 2 } else { 0 });
    }
    if args[0] != "bridge-gate" {
        eprintln!("rtis-eri: 未知子命令 '{}'\n{USAGE}", args[0]);
        return ExitCode::from(2);
    }

    let mut task_file: Option<String> = None;
    let mut mode = "auto".to_string();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--task-file" => {
                i += 1;
                task_file = args.get(i).cloned();
            }
            "--mode" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    if !matches!(v.as_str(), "auto" | "rp" | "legacy") {
                        eprintln!("rtis-eri: --mode 只接受 auto|rp|legacy，收到 '{v}'");
                        return ExitCode::from(2);
                    }
                    mode = v.clone();
                }
            }
            other => {
                eprintln!("rtis-eri: 未知参数 '{other}'\n{USAGE}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let Some(path) = task_file else {
        eprintln!("rtis-eri: 缺少 --task-file\n{USAGE}");
        return ExitCode::from(2);
    };

    // 读不到 / 解析不了任务文件时**不报错退出**，而是走 c(error) 分支产出一个
    // 结构完整的信封——调用方（rtis.py）靠 status 字段判路，不靠退出码。
    let task = match std::fs::read_to_string(&path) {
        Ok(raw) => match serde_json::from_str::<serde_json::Value>(&raw) {
            Ok(v) => v,
            Err(e) => {
                let reason = format!("bad task-file: invalid json: {e}");
                return print_bad_task(&reason, &mode);
            }
        },
        Err(e) => {
            let reason = format!("bad task-file: {e}");
            return print_bad_task(&reason, &mode);
        }
    };

    let out = bridge_gate(&task, &mode);
    println!("{}", serde_json::to_string(&out).unwrap_or_default());
    ExitCode::SUCCESS
}

fn print_bad_task(reason: &str, mode: &str) -> ExitCode {
    let env = serde_json::json!({
        "external_resource_review": error_review(reason),
        "adapter": {
            "resolver_used": "error",
            "mode": mode,
            "elapsed_ms": 0.0,
            "attempts": [],
        },
    });
    println!("{}", serde_json::to_string(&env).unwrap_or_default());
    ExitCode::SUCCESS
}
