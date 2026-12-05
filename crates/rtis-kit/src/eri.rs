//! ERI 统一 Resolve 网关（原 `eri_adapter.py`，M5 adapter）。
//!
//! 契约与 `eri_p2.py` 完全一致（`bridge-gate --task-file <json>`，stdout=JSON），
//! 供 `rtis.py` 的 `_eri_external_review()` 在 `RTIS_RESOLVER_MODE=rp` 时前置调用。
//!
//! 解析顺序（`--mode auto`，生产默认）：
//!   (a) `rp-resolve` CLI（新平台 resource-engine，字段级兼容 `eri resolve` 输出）
//!   (b) 回落 `eri_p2.py bridge-gate`（legacy 现行为）
//!   (c) 再失败返回 `status=error` 的 `external_resource_review`（绝不 panic）
//!
//! 输出：`{"external_resource_review": {...9 字段与 legacy 逐字段兼容...},
//!         "adapter": {"resolver_used": ..., "attempts": [...]}}`
//!
//! 为什么 legacy 分支仍是子进程：`eri_p2.py` 在另一个仓库
//! （`security-research-upgrade/eri/`），不在本 kit 的移植范围内。Rust 化的是
//! **adapter 本身**（选路、重试、字段映射、审计），不是它的下游。

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::paths;
use crate::proc;

/// `external_resource_review` 的 9 个规范字段（与 `eri_p2.bridge_gate` 输出一致）。
pub const REVIEW_FIELDS: [&str; 9] = [
    "status",
    "query_id",
    "candidate_count",
    "recommended_resources",
    "rejected_resources",
    "already_covered_by_internal",
    "capability_gaps",
    "detailed_research_required",
    "reason",
];

/// 中文概念 → 英文检索词桥表。与 `eri_p2.py` 同表，改动需两侧同步。
pub const CJK_BRIDGE: &[(&str, &[&str])] = &[
    ("落地页", &["landing", "redirect"]),
    ("跳转", &["redirect"]),
    ("资产", &["asset", "discovery"]),
    ("加密", &["crypto", "encryption"]),
    ("密文", &["crypto", "encryption"]),
    ("小程序", &["miniapp", "wechat"]),
    ("边缘", &["cdn", "edge"]),
    ("代理", &["proxy"]),
    ("移动", &["mobile", "android"]),
    ("安卓", &["android", "apk"]),
    ("接口", &["api"]),
    ("渗透", &["pentest"]),
    ("溯源", &["osint"]),
    ("口令", &["password"]),
    ("密码", &["password"]),
    ("端口", &["scan", "recon"]),
    ("跳板", &["tunnel", "pivot"]),
    ("隧道", &["tunnel"]),
];

/// 平台根目录（`~/code/pensting/rip-core`（2026-12-05 仓库更名，旧名 research-platform 已废弃））。
pub fn rt_platform() -> PathBuf {
    if let Ok(v) = std::env::var("RT_PLATFORM") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    Path::new(&home).join("code/pensting/rip-core")
}

/// 平台库默认路径（M8 切换后为生产库 `migrations/platform.db`）。
pub fn rp_db_default() -> PathBuf {
    rt_platform().join("migrations/platform.db")
}

/// legacy resolver 默认路径。
pub fn eri_p2_default() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    Path::new(&home).join("code/pensting/security-research-upgrade/eri/eri_p2.py")
}

/// 审计 JSONL 默认路径（kit 目录下 `adapter_audit.jsonl`）。
pub fn audit_default() -> PathBuf {
    paths::kit_home().join("adapter_audit.jsonl")
}

// ────────────────────────────────────────────── Python 语义小工具

/// Python 真值判定：`None`/`False`/`0`/`""`/`[]`/`{}` 为假。
pub fn py_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// `x or default`：`x` 为假值时取 `default`。
pub fn py_or(v: Option<&Value>, default: Value) -> Value {
    match v {
        Some(v) if py_truthy(v) => v.clone(),
        _ => default,
    }
}

/// Python `str(v)` 的近似：字符串原样，其余按 JSON 文本。
fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// Python `f"{x}"` 对 float 的形态：整数值补 `.0`。
pub fn fmt_py_float(x: f64) -> String {
    let s = format!("{x}");
    if s.contains('.') || s.contains('e') || s.contains("inf") || s.contains("NaN") {
        s
    } else {
        format!("{s}.0")
    }
}

/// 单次子进程超时（`RTIS_ERI_ADAPTER_TIMEOUT`，下限 1 秒，默认 5）。
pub fn timeout_secs() -> f64 {
    std::env::var("RTIS_ERI_ADAPTER_TIMEOUT")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|v| v.max(1.0))
        .unwrap_or(5.0)
}

// ────────────────────────────────────────────── 路径发现

/// 找 `rp-resolve` 二进制。
///
/// 注意与「依次尝试」的差别：`RTIS_RP_RESOLVE` 一旦设置就**只认它**，
/// 文件不存在直接返回 `None`，不再回落到 `target/*`——这是原实现的语义，
/// 用于让「指错了」显式失败而不是静默走另一个二进制。
pub fn find_rp_binary() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("RTIS_RP_RESOLVE") {
        if !v.trim().is_empty() {
            let p = PathBuf::from(&v);
            return if p.exists() { Some(p) } else { None };
        }
    }
    let base = rt_platform();
    for rel in ["target/debug/rp-resolve", "target/release/rp-resolve"] {
        let p = base.join(rel);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

// ────────────────────────────────────────────── 关键词推导

fn ascii_word_re() -> &'static regex::Regex {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"[a-zA-Z0-9+#.]{2,}").expect("静态正则"))
}

/// 整句任务目标 → 确定性检索词：ASCII 词元 + CJK 桥表。
///
/// 返回**已排序去重小写**的词表（对应 Python 的 `sorted(set(w.lower()))`）。
pub fn split_phrase(text: &str) -> Vec<String> {
    let mut out: Vec<String> = ascii_word_re()
        .find_iter(text)
        .map(|m| m.as_str().to_string())
        .filter(|t| t.chars().count() >= 2)
        .collect();
    for (cjk, en) in CJK_BRIDGE {
        if text.contains(cjk) {
            out.extend(en.iter().map(|s| s.to_string()));
        }
    }
    let mut set: Vec<String> = out
        .into_iter()
        .map(|w| w.to_lowercase())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    set.dedup();
    set
}

/// 与 `eri_p2.bridge_gate` 一致的关键词推导（`keywords` + `objective` + 画像维度值），
/// 另加 M8 修正：整句 objective/维度值经确定性拆词，避免整句 LIKE 预筛 `no_match`。
///
/// 顺序语义（与原实现逐条对应）：
/// 1. `keywords` 里长度 ≤24 的短词直接进；长句进拆词器
/// 2. `objective` 一律进拆词器
/// 3. 画像维度值里长度 >24 的进拆词器
/// 4. 去重保序（不 `sort`），截断到 16 个
pub fn derive_keywords(task: &Value) -> Vec<String> {
    let empty = Map::new();
    let profile = task.get("profile");
    let profile_obj: &Map<String, Value> = if py_truthy(profile.unwrap_or(&Value::Null)) {
        profile.and_then(|v| v.as_object()).unwrap_or(&empty)
    } else {
        &empty
    };
    let dims_val = if py_truthy(profile_obj.get("dims").unwrap_or(&Value::Null)) {
        profile_obj.get("dims")
    } else if py_truthy(profile_obj.get("dimensions").unwrap_or(&Value::Null)) {
        profile_obj.get("dimensions")
    } else {
        None
    };
    let dims_obj: &Map<String, Value> = dims_val.and_then(|v| v.as_object()).unwrap_or(&empty);

    let mut dim_words: Vec<String> = Vec::new();
    for v in dims_obj.values() {
        let val = if v.is_object() {
            v.get("value").cloned().unwrap_or(Value::Null)
        } else {
            v.clone()
        };
        if let Value::String(s) = &val {
            if !s.is_empty() {
                dim_words.push(s.clone());
            }
        } else if let Value::Array(items) = &val {
            for x in items {
                if py_truthy(x) {
                    dim_words.push(py_str(Some(x)));
                }
            }
        }
    }

    let objective = py_str(task.get("objective"));
    let mut base: Vec<String> = Vec::new();
    if let Some(Value::Array(kws)) = task.get("keywords") {
        for k in kws {
            if py_truthy(k) {
                base.push(py_str(Some(k)));
            }
        }
    }
    base.extend(dim_words.iter().cloned());

    // 短词直用；长句留待拆词
    let mut short: Vec<String> = Vec::new();
    let mut long_phrases: Vec<String> = Vec::new();
    for k in base {
        if k.chars().count() <= 24 {
            short.push(k);
        } else {
            long_phrases.push(k);
        }
    }
    let mut phrases: Vec<String> = vec![objective];
    phrases.extend(long_phrases);
    for p in phrases {
        short.extend(split_phrase(&p));
    }

    let mut out: Vec<String> = Vec::new();
    for k in short {
        let t = k.trim().to_string();
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
    }
    out.truncate(16);
    out
}

// ────────────────────────────────────────────── 子进程封装

/// 跑子进程并解析 stdout JSON。失败（超时/非零退出/坏 JSON）单次重试。
///
/// 返回 `data` 或错误串，**绝不 panic**（对应原实现的「绝不抛异常」）。
pub fn run_with_retry(cmd: &[String], timeout_secs: f64, retries: usize) -> Result<Value, String> {
    let timeout = std::time::Duration::from_millis((timeout_secs * 1000.0).max(1.0) as u64);
    let mut last_err = String::new();
    for _ in 0..=retries {
        match proc::run(cmd, timeout, None) {
            Ok(out) if out.timed_out => {
                last_err = format!("timeout after {}s", fmt_py_float(timeout_secs));
            }
            Ok(out) if out.code != 0 => {
                let stderr: String = out.stderr.trim().chars().take(120).collect();
                last_err = format!("rc={} stderr={}", out.code, stderr);
            }
            Ok(out) => {
                let raw = if out.stdout.trim().is_empty() {
                    "{}"
                } else {
                    out.stdout.as_str()
                };
                match serde_json::from_str::<Value>(raw) {
                    Ok(v) => return Ok(v),
                    Err(e) => last_err = format!("invalid json: {e}"),
                }
            }
            Err(e) => {
                let s = e.to_string();
                last_err = s.chars().take(200).collect();
            }
        }
    }
    Err(last_err)
}

// ────────────────────────────────────────────── 两条解析路径

/// (a) `rp-resolve` 路径：把 `eri resolve` 形状转成 `external_resource_review`。
pub fn resolve_via_rp(task: &Value, timeout: f64) -> Result<Value, String> {
    let binp = match find_rp_binary() {
        Some(p) => p,
        None => return Err("rp-resolve binary not found".to_string()),
    };
    let db = std::env::var("RTIS_RP_DB")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(rp_db_default);
    let db_str = db.to_string_lossy().to_string();
    if db_str != ":memory:" && !db.exists() {
        return Err(format!("rp db missing: {db_str}"));
    }
    let kws = derive_keywords(task);
    let task_id = {
        let t = py_str(task.get("task_id"));
        if t.is_empty() {
            "adhoc".to_string()
        } else {
            t
        }
    };
    let cmd: Vec<String> = vec![
        binp.to_string_lossy().to_string(),
        "--db".into(),
        db_str,
        "--keywords".into(),
        kws.join(","),
        "--limit".into(),
        "5".into(),
        "--task-id".into(),
        task_id,
    ];
    let data = run_with_retry(&cmd, timeout, 1)?;
    Ok(review_from_resolve(&data))
}

/// `eri resolve` 结果 → `external_resource_review`（与 `bridge_gate` 相同的 9 字段与二分规则）。
pub fn review_from_resolve(data: &Value) -> Value {
    let matched: Vec<Value> = match data.get("matched_resources") {
        Some(Value::Array(a)) => a.clone(),
        _ => vec![],
    };
    let mut recommended: Vec<Value> = Vec::new();
    let mut rejected: Vec<Value> = Vec::new();
    for r in &matched {
        let grade = py_str(r.get("grade"));
        let adoptable = r
            .get("adoptable_as_dependency")
            .map(py_truthy)
            .unwrap_or(false);
        if (grade == "A" || grade == "B") && adoptable {
            recommended.push(r.get("resource_id").cloned().unwrap_or(Value::Null));
        } else {
            let reason = py_or(r.get("license_note"), json!(format!("grade={grade}")));
            rejected.push(json!({
                "resource_id": r.get("resource_id").cloned().unwrap_or(Value::Null),
                "reason": reason,
            }));
        }
    }
    let gaps = py_or(data.get("capability_gaps"), json!([]));
    let has_gaps = py_truthy(&gaps);
    let status = py_or(data.get("search_status"), json!("no_match"));
    let candidate_count = data
        .get("retrieval_stats")
        .filter(|v| py_truthy(v))
        .and_then(|v| v.get("returned"))
        .cloned()
        .unwrap_or(json!(0));
    let covered = py_or(data.get("already_covered_by_internal"), json!([]));
    json!({
        "status": status,
        "query_id": data.get("query_id").cloned().unwrap_or(Value::Null),
        "candidate_count": candidate_count,
        "recommended_resources": recommended,
        "rejected_resources": rejected,
        "already_covered_by_internal": covered,
        "capability_gaps": gaps,
        "detailed_research_required": has_gaps,
        "reason": if has_gaps {
            "存在未映射的任务相关资源，需按需深读"
        } else {
            "内部能力已覆盖或无显著相关资源"
        },
    })
}

/// (b) legacy 路径：`eri_p2.py bridge-gate`。
pub fn resolve_via_legacy(task_file: &Path, timeout: f64) -> Result<Value, String> {
    let resolver = std::env::var("RTIS_ERI_RESOLVER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(eri_p2_default);
    if !resolver.exists() {
        return Err(format!(
            "legacy resolver missing: {}",
            resolver.to_string_lossy()
        ));
    }
    let cmd: Vec<String> = vec![
        paths::python_bin(),
        "-I".into(),
        resolver.to_string_lossy().to_string(),
        "bridge-gate".into(),
        "--task-file".into(),
        task_file.to_string_lossy().to_string(),
    ];
    let data = run_with_retry(&cmd, timeout, 1)?;
    match data.get("external_resource_review") {
        Some(v) if v.is_object() => Ok(v.clone()),
        _ => Err("legacy output missing external_resource_review".to_string()),
    }
}

/// (c) 两条路都不可用时的兜底 review。
pub fn error_review(reason: &str) -> Value {
    json!({
        "status": "error",
        "query_id": Value::Null,
        "candidate_count": 0,
        "recommended_resources": [],
        "rejected_resources": [],
        "already_covered_by_internal": [],
        "capability_gaps": [],
        "detailed_research_required": false,
        "reason": format!("rp 与 legacy resolver 均不可用: {reason}"),
    })
}

fn audit(record: &Value) {
    let path = std::env::var("RTIS_ERI_ADAPTER_AUDIT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(audit_default);
    if path == Path::new("off") {
        return;
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "{}", serde_json::to_string(record).unwrap_or_default());
    }
}

/// 统一入口：a(rp)->b(legacy)->c(error) / 指定单路。输出 adapter 顶层信封。
pub fn bridge_gate(task: &Value, mode: &str) -> Value {
    let t0 = Instant::now();
    let timeout = timeout_secs();
    let order: Vec<&str> = match mode {
        "rp" => vec!["rp"],
        "legacy" => vec!["legacy"],
        _ => vec!["rp", "legacy"],
    };

    let mut attempts: Vec<Value> = Vec::new();
    let mut review: Option<Value> = None;
    let mut used: &str = "error";

    // legacy 需要一个 task 文件，先写盘（auto/rp 模式不需要）。
    let tmp: Option<PathBuf> = if order.contains(&"legacy") {
        let p = rtis_search::util::temp_path(".json");
        match std::fs::write(&p, serde_json::to_string(task).unwrap_or_default()) {
            Ok(_) => Some(p),
            Err(_) => None,
        }
    } else {
        None
    };

    for kind in &order {
        let r = if *kind == "rp" {
            resolve_via_rp(task, timeout)
        } else {
            match tmp.as_deref() {
                Some(p) => resolve_via_legacy(p, timeout),
                None => Err("task 文件写入失败".to_string()),
            }
        };
        match r {
            Ok(data) => {
                attempts.push(json!({"path": kind, "ok": true, "error": Value::Null}));
                review = Some(data);
                used = kind;
                break;
            }
            Err(e) => {
                attempts.push(json!({"path": kind, "ok": false, "error": e}));
            }
        }
    }

    if review.is_none() {
        let err = attempts
            .iter()
            .map(|a| {
                let e = py_str(a.get("error"));
                if e.is_empty() {
                    "?".to_string()
                } else {
                    e
                }
            })
            .collect::<Vec<_>>()
            .join("; ");
        review = Some(error_review(&err));
        used = "error";
    }
    if let Some(p) = &tmp {
        let _ = std::fs::remove_file(p);
    }

    let elapsed_ms = rtis_search::util::elapsed_ms(t0);
    let review = review.unwrap_or_else(|| error_review("unknown"));
    audit(&json!({
        "at": rtis_search::util::now_iso_secs(),
        "mode": mode,
        "resolver_used": used,
        "status": review.get("status").cloned().unwrap_or(Value::Null),
        "elapsed_ms": elapsed_ms,
        "attempts": attempts,
    }));
    json!({
        "external_resource_review": review,
        "adapter": {
            "resolver_used": used,
            "mode": mode,
            "elapsed_ms": elapsed_ms,
            "attempts": attempts,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_tokens_and_cjk_bridge_are_both_collected() {
        let got = split_phrase("白牌站群落地页 hex2bin 参数分析");
        assert!(got.contains(&"hex2bin".to_string()), "{got:?}");
        assert!(got.contains(&"landing".to_string()), "{got:?}");
        assert!(got.contains(&"redirect".to_string()), "{got:?}");
        // sorted + dedup + lower
        let mut sorted = got.clone();
        sorted.sort();
        assert_eq!(got, sorted);
    }

    #[test]
    fn split_phrase_drops_single_char_ascii() {
        let got = split_phrase("a b cc");
        assert_eq!(got, vec!["cc".to_string()]);
    }

    #[test]
    fn derive_keywords_matches_python_order() {
        let task = json!({
            "task_id": "shadow-m5-landing",
            "objective": "白牌站群落地页 hex2bin 参数分析",
            "keywords": ["落地页", "hex2bin", "跳转"],
            "profile": {"dims": {"business_type": {"value": "white-label-landing"}}},
            "skills": [], "workflows": []
        });
        let kw = derive_keywords(&task);
        // 前三个是 keywords 原样（短词直用），business_type 短词直用，
        // 之后才是 objective 拆出来的英文桥词。
        assert_eq!(
            &kw[..4],
            &["落地页", "hex2bin", "跳转", "white-label-landing"]
        );
        assert!(kw.len() <= 16);
    }

    #[test]
    fn long_dimension_values_get_split() {
        let long = "这是一个非常长的画像维度值需要被拆成检索词才能做预筛";
        assert!(long.chars().count() > 24);
        let task = json!({
            "objective": "",
            "keywords": [],
            "profile": {"dimensions": {"biz": {"value": long}}}
        });
        let kw = derive_keywords(&task);
        assert!(!kw.contains(&long.to_string()), "长句不该整句出现: {kw:?}");
    }

    #[test]
    fn review_maps_grade_a_b_only_when_adoptable() {
        let data = json!({
            "search_status": "ok",
            "query_id": "q1",
            "retrieval_stats": {"returned": 7},
            "matched_resources": [
                {"resource_id": "r-a", "grade": "A", "adoptable_as_dependency": true},
                {"resource_id": "r-b", "grade": "B", "adoptable_as_dependency": false},
                {"resource_id": "r-c", "grade": "C", "adoptable_as_dependency": true,
                 "license_note": "GPL 传染"},
                {"resource_id": "r-d", "grade": "A", "adoptable_as_dependency": true}
            ],
            "capability_gaps": [],
            "already_covered_by_internal": ["s-1"]
        });
        let r = review_from_resolve(&data);
        assert_eq!(r["status"], "ok");
        assert_eq!(r["candidate_count"], 7);
        assert_eq!(r["recommended_resources"], json!(["r-a", "r-d"]));
        assert_eq!(r["rejected_resources"].as_array().unwrap().len(), 2);
        assert_eq!(r["rejected_resources"][0]["reason"], "grade=B");
        assert_eq!(r["rejected_resources"][1]["reason"], "GPL 传染");
        assert_eq!(r["detailed_research_required"], false);
    }

    #[test]
    fn gaps_flip_detailed_research_and_reason() {
        let data = json!({"matched_resources": [], "capability_gaps": [{"gap": "x"}]});
        let r = review_from_resolve(&data);
        assert_eq!(r["status"], "no_match");
        assert_eq!(r["detailed_research_required"], true);
        assert_eq!(r["reason"], "存在未映射的任务相关资源，需按需深读");
        assert_eq!(r["candidate_count"], 0);
    }

    #[test]
    fn error_review_has_all_nine_fields() {
        let r = error_review("boom");
        for f in REVIEW_FIELDS {
            assert!(r.get(f).is_some(), "缺字段 {f}");
        }
        assert_eq!(r["status"], "error");
        assert_eq!(r["reason"], "rp 与 legacy resolver 均不可用: boom");
    }

    #[test]
    fn py_float_formatting_matches_python() {
        assert_eq!(fmt_py_float(5.0), "5.0");
        assert_eq!(fmt_py_float(1.5), "1.5");
        assert_eq!(fmt_py_float(0.0), "0.0");
    }

    #[test]
    fn timeout_env_is_clamped_to_one_second() {
        let old = std::env::var("RTIS_ERI_ADAPTER_TIMEOUT").ok();
        unsafe {
            std::env::set_var("RTIS_ERI_ADAPTER_TIMEOUT", "0.2");
        }
        assert_eq!(timeout_secs(), 1.0);
        unsafe {
            std::env::set_var("RTIS_ERI_ADAPTER_TIMEOUT", "7.5");
        }
        assert_eq!(timeout_secs(), 7.5);
        unsafe {
            std::env::set_var("RTIS_ERI_ADAPTER_TIMEOUT", "not-a-number");
        }
        assert_eq!(timeout_secs(), 5.0);
        match old {
            Some(v) => unsafe { std::env::set_var("RTIS_ERI_ADAPTER_TIMEOUT", v) },
            None => unsafe { std::env::remove_var("RTIS_ERI_ADAPTER_TIMEOUT") },
        }
    }

    #[test]
    fn bridge_gate_never_panics_when_both_paths_missing() {
        let old_bin = std::env::var("RTIS_RP_RESOLVE").ok();
        let old_res = std::env::var("RTIS_ERI_RESOLVER").ok();
        let old_audit = std::env::var("RTIS_ERI_ADAPTER_AUDIT").ok();
        unsafe {
            std::env::set_var("RTIS_RP_RESOLVE", "/nonexistent/rp-resolve");
            std::env::set_var("RTIS_ERI_RESOLVER", "/nonexistent/eri_p2.py");
            std::env::set_var("RTIS_ERI_ADAPTER_AUDIT", "off");
        }
        let out = bridge_gate(&json!({"task_id": "t", "objective": "x"}), "auto");
        assert_eq!(out["external_resource_review"]["status"], "error");
        assert_eq!(out["adapter"]["resolver_used"], "error");
        assert_eq!(out["adapter"]["attempts"].as_array().unwrap().len(), 2);
        assert!(out["external_resource_review"]["reason"]
            .as_str()
            .unwrap()
            .contains("rp 与 legacy resolver 均不可用"));
        for (k, v) in [
            ("RTIS_RP_RESOLVE", old_bin),
            ("RTIS_ERI_RESOLVER", old_res),
            ("RTIS_ERI_ADAPTER_AUDIT", old_audit),
        ] {
            match v {
                Some(v) => unsafe { std::env::set_var(k, v) },
                None => unsafe { std::env::remove_var(k) },
            }
        }
    }
}
