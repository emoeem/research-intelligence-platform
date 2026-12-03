//! `rtis-shadow`：影子对照 CLI（原 `shadow_compare.py`）。
//!
//! 无参数运行：对三条固定画像跑 legacy 与 rp 两路，打印摘要并写
//! `<kit>/shadow_report.json`。`RTIS_SHADOW_REPORT` 可覆盖落盘路径。

use std::process::ExitCode;

use rtis_kit::shadow;

/// Python `repr(str)` 的近似：优先单引号，含单引号且不含双引号时切双引号。
fn py_repr_string(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Python `repr()`：list/str 内元素用它。
fn py_repr(v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        Value::Null => "None".to_string(),
        Value::Bool(b) => {
            if *b {
                "True".into()
            } else {
                "False".into()
            }
        }
        Value::String(s) => py_repr_string(s),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => {
            let inner: Vec<String> = a.iter().map(py_repr).collect();
            format!("[{}]", inner.join(", "))
        }
        Value::Object(o) => {
            let inner: Vec<String> = o
                .iter()
                .map(|(k, v)| format!("{}: {}", py_repr_string(k), py_repr(v)))
                .collect();
            format!("{{{}}}", inner.join(", "))
        }
    }
}

/// Python `str()`：顶层标量不加引号（f-string 里 `{x}` 走的就是 str）。
fn py_str(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => py_repr(other),
    }
}

fn main() -> ExitCode {
    let report = shadow::build_report();
    let out_path = std::env::var("RTIS_SHADOW_REPORT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(shadow::report_path);

    if let Some(results) = report.get("results").and_then(|v| v.as_array()) {
        for r in results {
            println!("== {} ==", r["query"].as_str().unwrap_or(""));
            println!(
                "  legacy: status={} n={} rec={}",
                py_str(&r["legacy_status"]),
                py_str(&r["legacy_candidates"]),
                py_str(&r["legacy_recommended"]),
            );
            println!(
                "  rp    : status={} n={} rec={}",
                py_str(&r["rp_status"]),
                py_str(&r["rp_candidates"]),
                py_str(&r["rp_recommended"]),
            );
            let n = r["diffs"].as_array().map(|a| a.len()).unwrap_or(0);
            let e = r["expected"].as_array().map(|a| a.len()).unwrap_or(0);
            let a = r["anomaly"].as_array().map(|a| a.len()).unwrap_or(0);
            println!("  diffs: {n} (expected {e}, anomaly {a})");
            for d in r["expected"].as_array().cloned().unwrap_or_default() {
                println!(
                    "    [expected] {}: {}",
                    d["field"].as_str().unwrap_or(""),
                    d["why"].as_str().unwrap_or("")
                );
            }
            for d in r["anomaly"].as_array().cloned().unwrap_or_default() {
                println!("    [ANOMALY] {}", py_repr(&d));
            }
        }
    }

    let text = serde_json::to_string_pretty(&report).unwrap_or_default();
    match std::fs::write(&out_path, text + "\n") {
        Ok(_) => {}
        Err(e) => {
            eprintln!("rtis-shadow: 报告写入失败 {}: {e}", out_path.display());
            return ExitCode::from(1);
        }
    }

    println!(
        "\nsummary: {} queries, expected={}, anomaly={}, verdict={}",
        report["queries"],
        report["expected_diffs"],
        report["anomalies"],
        report["verdict"].as_str().unwrap_or("")
    );
    println!("report: {}", out_path.display());
    ExitCode::SUCCESS
}
