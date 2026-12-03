//! 影子对照（M8 切流材料，原 `shadow_compare.py`）。
//!
//! 同一个 task 上下文分别经 legacy 与 rp 取 Resolve 结果，字段级 diff。
//!
//! - legacy：直调 `eri_p2.py bridge-gate`（生产现行为，跨仓库，仍走子进程）
//! - rp：本 crate 的 [`crate::eri::bridge_gate`] `--mode rp`（纯 rp 路径，不经 fallback）
//!
//! 差异分类：
//! - `expected`：可归因到已记录的平台简化（缺 topics 轴 / 权重两轴 / 缺 CJK 桥 /
//!   license 元数据缺失 / 无 skill_mappings、resource_categories 表）
//! - `anomaly`：`status=error` 或无法归因的差异
//!
//! 输出：stdout 摘要 + `<kit>/shadow_report.json`（M8 材料留存）。
//!
//! 与 Python 版的实现差异：rp 侧改为**同进程调用**，不再 spawn 自己。
//! 两者输出等价（同一个 `bridge_gate`），少一次进程启动与临时文件。

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::eri;
use crate::paths;
use crate::proc;

/// 三条固定的任务画像（与 Python 版逐字一致，改动即失去历史可比性）。
pub fn queries() -> Vec<(&'static str, Value)> {
    vec![
        (
            "落地页（白牌站群）",
            json!({
                "task_id": "shadow-m5-landing",
                "objective": "白牌站群落地页 hex2bin 参数分析",
                "keywords": ["落地页", "hex2bin", "跳转"],
                "profile": {"dims": {"business_type": {"value": "white-label-landing"}}},
                "skills": [], "workflows": [],
            }),
        ),
        (
            "api security",
            json!({
                "task_id": "shadow-m5-api",
                "objective": "API 未授权访问与 swagger 泄露检测",
                "keywords": ["api", "security", "swagger"],
                "profile": {"dims": {}},
                "skills": [], "workflows": [],
            }),
        ),
        (
            "android",
            json!({
                "task_id": "shadow-m5-android",
                "objective": "Android 应用渗透 frida 工具链",
                "keywords": ["android", "security"],
                "profile": {"dims": {"business_type": {"value": "mobile"}}},
                "skills": [], "workflows": [],
            }),
        ),
    ]
}

/// 每个字段的差异 → 平台已记录简化的归因（预期差异）。
pub fn expected_rules() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "candidate_count",
            "命中集差异：platform 缺 topics 轴、缺 CJK 桥、权重两轴(0.6/0.4)简化",
        ),
        ("status", "命中集差异（同上），no_match vs ok"),
        (
            "recommended_resources",
            "license 元数据缺失(platform 恒 UNKNOWN -> adoptable=false)+命中集差异",
        ),
        ("rejected_resources", "license 元数据缺失+命中集差异"),
        (
            "matched_ids",
            "词元 blob 组成不同(platform: name+description+url)与权重简化",
        ),
        (
            "already_covered_by_internal",
            "platform 无 skill_mappings 表，恒空",
        ),
        (
            "capability_gaps",
            "platform 无 skill_mappings 表，恒空 -> detailed_research_required 恒 false",
        ),
        ("detailed_research_required", "capability_gaps 恒空所致"),
        ("reason", "capability_gaps 联动文案"),
    ]
}

fn why_for(field: &str) -> Option<&'static str> {
    expected_rules()
        .into_iter()
        .find(|(f, _)| *f == field)
        .map(|(_, w)| w)
}

/// legacy 路径：`eri_p2.py bridge-gate`。
pub fn run_legacy(task: &Value) -> Value {
    let resolver = std::env::var("RTIS_ERI_RESOLVER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(eri::eri_p2_default);
    let tmp = rtis_search::util::temp_path(".json");
    let written = std::fs::write(&tmp, serde_json::to_string(task).unwrap_or_default()).is_ok();
    let out = if written {
        let cmd: Vec<String> = vec![
            paths::python_bin(),
            "-I".into(),
            resolver.to_string_lossy().to_string(),
            "bridge-gate".into(),
            "--task-file".into(),
            tmp.to_string_lossy().to_string(),
        ];
        proc::run(&cmd, std::time::Duration::from_secs(60), None)
    } else {
        Err(std::io::Error::other("task 文件写入失败"))
    };
    let _ = std::fs::remove_file(&tmp);
    match out {
        Ok(o) if o.code == 0 => {
            let v: Value = serde_json::from_str(if o.stdout.trim().is_empty() {
                "{}"
            } else {
                &o.stdout
            })
            .unwrap_or_else(|_| json!({}));
            match v.get("external_resource_review") {
                Some(r) if eri::py_truthy(r) => r.clone(),
                _ => json!({"status": "error"}),
            }
        }
        _ => json!({"status": "error"}),
    }
}

/// rp 路径：同进程调 `bridge_gate(task, "rp")`。
pub fn run_rp(task: &Value) -> Value {
    let env = eri::bridge_gate(task, "rp");
    match env.get("external_resource_review") {
        Some(r) if eri::py_truthy(r) => r.clone(),
        _ => json!({"status": "error"}),
    }
}

/// 把 `recommended_resources` / `rejected_resources` / `already_covered_by_internal`
/// 这类「资产集合」规约成 id 集合。既接受字符串，也接受带 `resource_id` 的对象。
pub fn ids(items: Option<&Value>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(Value::Array(a)) = items {
        for x in a {
            if let Some(s) = x.as_str() {
                out.insert(s.to_string());
            } else if let Some(id) = x.get("resource_id").and_then(|v| v.as_str()) {
                out.insert(id.to_string());
            }
        }
    }
    out
}

fn set_union(a: BTreeSet<String>, b: BTreeSet<String>) -> BTreeSet<String> {
    a.into_iter().chain(b).collect()
}

fn json_opt(v: Option<&Value>) -> Value {
    v.cloned().unwrap_or(Value::Null)
}

/// 字段级 diff。`query_id` 恒不同（两侧各自生成时间戳 id），设计上排除。
pub fn diff_review(legacy: &Value, rp: &Value) -> Vec<Value> {
    let mut diffs = Vec::new();

    let lm = set_union(
        ids(legacy.get("recommended_resources")),
        ids(legacy.get("rejected_resources")),
    );
    let rm = set_union(
        ids(rp.get("recommended_resources")),
        ids(rp.get("rejected_resources")),
    );
    if lm != rm {
        diffs.push(json!({
            "field": "matched_ids",
            "legacy_only": lm.difference(&rm).cloned().collect::<Vec<_>>(),
            "rp_only": rm.difference(&lm).cloned().collect::<Vec<_>>(),
        }));
    }

    for f in ["status", "candidate_count", "detailed_research_required"] {
        let a = json_opt(legacy.get(f));
        let b = json_opt(rp.get(f));
        if a != b {
            diffs.push(json!({"field": f, "legacy": a, "rp": b}));
        }
    }

    if ids(legacy.get("already_covered_by_internal")) != ids(rp.get("already_covered_by_internal"))
    {
        diffs.push(json!({
            "field": "already_covered_by_internal",
            "legacy": json_opt(legacy.get("already_covered_by_internal")),
            "rp": json_opt(rp.get("already_covered_by_internal")),
        }));
    }

    let lc = legacy
        .get("capability_gaps")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    let rc = rp
        .get("capability_gaps")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    if ids(legacy.get("capability_gaps")) != ids(rp.get("capability_gaps")) {
        diffs.push(json!({
            "field": "capability_gaps",
            "legacy_count": lc,
            "rp_count": rc,
        }));
    }

    let la = json_opt(legacy.get("reason"));
    let ra = json_opt(rp.get("reason"));
    if la != ra {
        diffs.push(json!({"field": "reason", "legacy": la, "rp": ra}));
    }

    diffs
}

/// 把 diff 分成「可归因」与「异常」。
pub fn classify(diffs: &[Value]) -> (Vec<Value>, Vec<Value>) {
    let mut expected = Vec::new();
    let mut anomaly = Vec::new();
    for d in diffs {
        let field = d.get("field").and_then(|v| v.as_str()).unwrap_or("");
        let ls = py_str_of(d.get("legacy"));
        let rs = py_str_of(d.get("rp"));
        if ls.contains("error") || rs.contains("error") {
            anomaly.push(with_why(d, "任一侧 status=error"));
        } else if let Some(why) = why_for(field) {
            expected.push(with_why(d, why));
        } else {
            anomaly.push(with_why(d, "无归因规则"));
        }
    }
    (expected, anomaly)
}

fn py_str_of(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn with_why(d: &Value, why: &str) -> Value {
    let mut m = d.as_object().cloned().unwrap_or_default();
    m.insert("why".to_string(), json!(why));
    Value::Object(m)
}

/// 跑完全部三条查询，返回 `shadow_report.json` 的内容。
pub fn build_report() -> Value {
    let mut results = Vec::new();
    for (name, task) in queries() {
        let legacy = run_legacy(&task);
        let rp = run_rp(&task);
        let diffs = diff_review(&legacy, &rp);
        let (expected, anomaly) = classify(&diffs);
        results.push(json!({
            "query": name,
            "task_id": task.get("task_id").cloned().unwrap_or(Value::Null),
            "legacy_status": legacy.get("status").cloned().unwrap_or(Value::Null),
            "rp_status": rp.get("status").cloned().unwrap_or(Value::Null),
            "legacy_candidates": legacy.get("candidate_count").cloned().unwrap_or(Value::Null),
            "rp_candidates": rp.get("candidate_count").cloned().unwrap_or(Value::Null),
            "legacy_recommended": legacy.get("recommended_resources").cloned().unwrap_or(Value::Null),
            "rp_recommended": rp.get("recommended_resources").cloned().unwrap_or(Value::Null),
            "diffs": diffs,
            "expected": expected,
            "anomaly": anomaly,
        }));
    }

    let total_exp: usize = results
        .iter()
        .map(|r| r["expected"].as_array().map(|a| a.len()).unwrap_or(0))
        .sum();
    let total_ano: usize = results
        .iter()
        .map(|r| r["anomaly"].as_array().map(|a| a.len()).unwrap_or(0))
        .sum();

    json!({
        "generated_at": rtis_search::util::now_iso_secs(),
        "queries": results.len(),
        "expected_diffs": total_exp,
        "anomalies": total_ano,
        "verdict": if total_ano == 0 { "all_diffs_explained" } else { "needs_review" },
        "results": results,
    })
}

/// 报告落盘路径（`<kit>/shadow_report.json`）。
pub fn report_path() -> PathBuf {
    paths::kit_home().join("shadow_report.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_accepts_strings_and_objects() {
        let v = json!([{"resource_id": "a"}, "b", {"x": 1}]);
        let got = ids(Some(&v));
        assert_eq!(got.into_iter().collect::<Vec<_>>(), vec!["a", "b"]);
    }

    #[test]
    fn identical_reviews_produce_no_diffs() {
        let r = json!({
            "status": "ok", "candidate_count": 3, "detailed_research_required": false,
            "recommended_resources": ["a"], "rejected_resources": [],
            "already_covered_by_internal": [], "capability_gaps": [], "reason": "r"
        });
        assert!(diff_review(&r, &r).is_empty());
    }

    #[test]
    fn status_difference_is_attributed_to_expected_rules() {
        let a = json!({"status": "ok", "candidate_count": 1});
        let b = json!({"status": "no_match", "candidate_count": 1});
        let diffs = diff_review(&a, &b);
        assert_eq!(diffs.len(), 1);
        let (expected, anomaly) = classify(&diffs);
        assert_eq!(anomaly.len(), 0);
        assert_eq!(expected.len(), 1);
        assert!(expected[0]["why"].as_str().unwrap().contains("命中集差异"));
    }

    #[test]
    fn error_status_is_anomaly_not_expected() {
        let a = json!({"status": "error"});
        let b = json!({"status": "ok"});
        let (expected, anomaly) = classify(&diff_review(&a, &b));
        assert_eq!(expected.len(), 0);
        assert_eq!(anomaly.len(), 1);
        assert_eq!(anomaly[0]["why"], "任一侧 status=error");
    }

    #[test]
    fn unknown_field_falls_into_anomaly() {
        let a = json!({"status": "ok", "mystery": 1});
        let b = json!({"status": "ok", "mystery": 2});
        // mystery 不在 diff_review 的比对字段里，所以不产生 diff —— 用构造的 diff 验分类器
        assert!(diff_review(&a, &b).is_empty());
        let (expected, anomaly) = classify(&[json!({"field": "mystery"})]);
        assert_eq!(expected.len(), 0);
        assert_eq!(anomaly.len(), 1);
        assert_eq!(anomaly[0]["why"], "无归因规则");
    }

    #[test]
    fn matched_ids_diff_reports_both_sides() {
        let a = json!({"recommended_resources": [{"resource_id": "x"}]});
        let b = json!({"rejected_resources": [{"resource_id": "y"}]});
        let diffs = diff_review(&a, &b);
        let m = diffs
            .iter()
            .find(|d| d["field"] == "matched_ids")
            .expect("应有 matched_ids 差异");
        assert_eq!(m["legacy_only"], json!(["x"]));
        assert_eq!(m["rp_only"], json!(["y"]));
    }

    #[test]
    fn query_fixtures_are_the_three_historical_ones() {
        let q = queries();
        assert_eq!(q.len(), 3);
        assert_eq!(q[0].1["task_id"], "shadow-m5-landing");
        assert_eq!(q[2].1["task_id"], "shadow-m5-android");
    }
}
