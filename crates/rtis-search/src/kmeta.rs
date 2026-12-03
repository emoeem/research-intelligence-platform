//! `k_meta` 运行时同步（P0-1）的 Rust 实现。
//!
//! 背景：`poc` 表有写入路径，`k_meta` 表没有——新知识永远进不了知识层，
//! `redteam_poc_search(archetype=/type=)` 会静默丢弃它们（bridge 里 `continue`）。
//!
//! 纪律（与 `curation/README.md` 一致，三条都是硬约束）：
//!   1. **只降不升**：永不自动给出 `K4` / `lifecycle=Verified`；
//!   2. **不改 `poc.verified`**：证据等级只由 `k_meta` 承载；
//!   3. **人工 curation 优先**：已有 `k_meta` 行默认只补空字段，只有 `refresh` 才覆盖。
//!
//! 这三条不是风格问题。第 1 条错一次，库里就会多出一批「看起来已实测验证」的条目，
//! 而实际只有一条 `verified_note` 写着"待验证"；第 3 条错一次，人手工标注的
//! 站型/技术栈会被机器推导值冲掉，且没有痕迹可查。
//!
//! # 从 Python 移植
//!
//! 原实现是 `integrations/rtis/kmeta_sync.py`（186 行），本模块是**唯一实现**：
//! Python 侧已删除该文件，`rt.py` 改为调 `rtis-search {"cmd":"sync","id":N}`。
//! 两份实现必然分叉，而分叉的表现是「SQLite 里看着都对，只是某天开始新条目
//! 查不到」——不报错，只静默少结果。
//!
//! 移植时对齐了 578 行回填结果：`normalized_type` / `evidence_level` / `lifecycle` /
//! `dedup_key` / `archetypes` 五个字段与 Python 版**逐行零差异**。
//!
//! 唯一的行为差异是 `has_concrete_echo` 的正则：Python 版第二条 `\b\d{3}\b…` 带
//! `re.I` 但模式里没有字母，等价于不带 flag；Rust 版直接编译成同样的语义，
//! 并把编译失败的兜底写成「跳过该条模式」而不是 panic —— 正则常量是自己写的，
//! 真有语法错应该在测试里红，不该让生产路径崩。

use std::sync::OnceLock;

use regex::Regex;
use rusqlite::{params, Connection};
use serde_json::json;

/// `kind` → `normalized_type`（大小写不敏感；未识别的归 `Other`）。
pub fn normalize_type(kind: Option<&str>) -> &'static str {
    match kind.unwrap_or("").trim().to_lowercase().as_str() {
        "rule" => "Rule",
        "method" => "Method",
        "case" => "Case",
        "playbook" => "Playbook",
        "skill" => "Skill",
        "template" => "Template",
        "poc" | "exp" | "exploit" => "PoC",
        "script" => "Script",
        "payload" => "Payload",
        "tool" => "Tool",
        _ => "Other",
    }
}

/// 哪些 `kind` 值得进知识层。
///
/// 刻意不含 `template`：nuclei 模板有 14000+ 条，全灌进 `k_meta` 会把知识层变成
/// 一堆没有证据等级的噪音，反而让 `type=` 过滤失去意义。
///
/// **但 `poc`/`script`/`exp`/`payload` 是有的**：这些是「自己写的判定脚本与打法」，
/// 不是批量导入的模板。早期把它们一并排除，导致 900011「网关统一 200 导致假阳性」
/// 这类反知识进不了知识层——检索命中它，`negative` 注解却查不到（`known:false`）。
/// 判据不是「听起来像不像方法论」，而是「是不是人写下的一条经验」。
pub fn is_knowledge_kind(kind: Option<&str>) -> bool {
    matches!(
        kind.unwrap_or("").trim().to_lowercase().as_str(),
        "rule"
            | "method"
            | "case"
            | "playbook"
            | "skill"
            | "poc"
            | "script"
            | "exp"
            | "exploit"
            | "payload"
            | ""
    )
}

/// 反知识标记 → 补 `archetypes=["stop-condition"]`。
const NEGATIVE_TAGS: [&str; 6] = [
    "negative",
    "反知识",
    "负知识",
    "false-positive",
    "false_positive",
    "stop-condition",
];

/// `verified_note` 的「具体回显」判据：命令 / 状态码 / 字节数 / 计数 / HTTP 动词。
///
/// 语义是「这句话里有没有别人能复现的硬事实」，不是「写得长不长」。
/// 一条 note 写「已确认存在」但不给回显 → K0；写了 `curl -I` 拿到 `HTTP/1.1 403` → K2/K3。
fn echo_patterns() -> &'static Vec<Regex> {
    static PATS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATS.get_or_init(|| {
        [
            r"(?i)\b(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\s+/",
            r"\b\d{3}\b\s*(?:→|->|=>|:)?\s*(?:OK|ok|HTTP|status)?",
            // 工具名要够宽：只列 curl/nmap 这几家，会把 ffmpeg、openssl、redis-cli
            // 这些同样能产出可复现回显的工具漏掉（900079 就因此被判成 K0）。
            r"(?i)\b(curl|wget|nmap|nuclei|sqlmap|httpx|ffuf|ffmpeg|openssl|nc|dig|host|\
                redis-cli|mysql|psql|ssh|git|docker|podman|kubectl|rclone|aws|gcloud|az)\b",
            r"(?i)\b\d+\s*(?:bytes|B\b|KB|MB|GiB|条|行|个|records?|rows?)\b",
            r"(?i)\b(HTTP/\d|status\s*code|响应|回显|header|body)\b",
            // 引号包裹的技术原文：`Protocol 'http' not on whitelist`、
            // `Unsafe file name` —— 别人能据此复现，就是证据。要求含字母且长度≥4，
            // 避免把「他说'不行'」这类自然语言也算进来。
            r"['\u{2018}\u{201c}`][A-Za-z][^'\u{2019}\u{201d}`]{3,}['\u{2019}\u{201d}`]",
            // 中文数字计数：三条 / 两个 / 五处 —— 中文语料里最常见的量化写法
            r"[一二三四五六七八九十两]\s*(?:条|个|处|种|次|类|家|台)",
        ]
        .iter()
        .filter_map(|p| Regex::new(p).ok())
        .collect()
    })
}

pub fn has_concrete_echo(note: Option<&str>) -> bool {
    let s = note.unwrap_or("").trim();
    if s.is_empty() {
        return false;
    }
    echo_patterns().iter().any(|p| p.is_match(s))
}

/// 保守判定证据等级，只降不升；K4 永不自动给。
///
/// K3 要求「有具体回显 + 有 engagement（说明是在某个授权范围里实测的）」；
/// 只有回显没 engagement 的记 K2 —— 无法证明那是在真实目标上跑的。
pub fn evidence_level(
    row_verified_note: Option<&str>,
    source_url: Option<&str>,
    engagement_id: Option<&str>,
) -> &'static str {
    let note = row_verified_note.unwrap_or("").trim();
    if !note.is_empty() && has_concrete_echo(Some(note)) {
        return if engagement_id.unwrap_or("").trim().is_empty() {
            "K2"
        } else {
            "K3"
        };
    }
    if note.is_empty() && !source_url.unwrap_or("").trim().is_empty() {
        return "K1";
    }
    "K0"
}

pub fn lifecycle_for(level: &str, verified: bool) -> &'static str {
    match (level, verified) {
        ("K2" | "K3", true) => "Field-validated",
        ("K1" | "K2" | "K3", _) => "Researched",
        _ => "Discovered",
    }
}

/// 拆标签。分隔符与 Python 版一致（`,` `;` `|`），并去掉 `#` 前缀与首尾空白。
pub fn split_tags(tags: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags.unwrap_or("").split([',', ';', '|']) {
        let t = t.trim().trim_matches('#').trim();
        if !t.is_empty() && !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    }
    out
}

/// 反知识标记 → `archetypes=["stop-condition"]`；其余为空。
pub fn archetypes_from_tags(tags: &[String]) -> Vec<String> {
    let hit = tags
        .iter()
        .any(|t| NEGATIVE_TAGS.contains(&t.to_lowercase().as_str()));
    if hit {
        vec!["stop-condition".to_string()]
    } else {
        vec![]
    }
}

/// `<kind>:<code>`，但 `code` 自带命名空间前缀时不再重复拼一次。
///
/// `skill:hunt-x` 的 kind 是 Skill，直接拼会得到 `skill:skill:hunt-x`——
/// 同一条知识两个键，去重就失效了。
pub fn dedup_key(kind: Option<&str>, code: Option<&str>) -> String {
    let k = kind.unwrap_or("").to_lowercase();
    let c = code.unwrap_or("");
    if !k.is_empty() && c.to_lowercase().starts_with(&format!("{k}:")) {
        return c.to_string();
    }
    format!("{k}:{c}")
}

/// 一条 `poc` 行里推导 `k_meta` 需要的字段（只取用得上的，避免把整行搬来搬去）。
#[derive(Debug, Clone, Default)]
pub struct PocRow {
    pub id: i64,
    pub kind: String,
    pub code: String,
    pub tags: String,
    pub verified_note: String,
    pub source_url: String,
    pub engagement_id: String,
    pub verified: i64,
}

impl PocRow {
    /// 从 `poc` 表读一行。`engagement_id` 在部分历史库里不存在，缺失时视为空。
    pub fn load(conn: &Connection, id: i64) -> rusqlite::Result<Option<PocRow>> {
        let has_eng: bool = conn
            .prepare("SELECT COUNT(*) FROM pragma_table_info('poc') WHERE name='engagement_id'")
            .and_then(|mut s| s.query_row([], |r| r.get::<_, i64>(0)))
            .map(|n| n > 0)
            .unwrap_or(false);
        let eng_expr = if has_eng {
            "COALESCE(engagement_id,'')"
        } else {
            "''"
        };
        let sql = format!(
            "SELECT id, COALESCE(kind,''), COALESCE(code,''), COALESCE(tags,''),
                    COALESCE(verified_note,''), COALESCE(source_url,''), {eng_expr},
                    COALESCE(verified,0)
               FROM poc WHERE id = ?1"
        );
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query(params![id])?;
        match rows.next()? {
            Some(r) => Ok(Some(PocRow {
                id: r.get(0)?,
                kind: r.get(1)?,
                code: r.get(2)?,
                tags: r.get(3)?,
                verified_note: r.get(4)?,
                source_url: r.get(5)?,
                engagement_id: r.get(6)?,
                verified: r.get(7)?,
            })),
            None => Ok(None),
        }
    }
}

/// 同步结果。
#[derive(Debug, Clone, PartialEq)]
pub enum SyncAction {
    Inserted,
    Merged(Vec<String>),
    Skipped(String),
}

impl SyncAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            SyncAction::Inserted => "inserted",
            SyncAction::Merged(_) => "merged",
            SyncAction::Skipped(_) => "skipped",
        }
    }
    pub fn to_json(&self, level: &str, ntype: &str, lifecycle: &str) -> serde_json::Value {
        match self {
            SyncAction::Inserted => json!({
                "action": "inserted", "evidence_level": level,
                "normalized_type": ntype, "lifecycle": lifecycle,
            }),
            SyncAction::Merged(f) => json!({ "action": "merged", "fields": f }),
            SyncAction::Skipped(r) => json!({ "action": "skipped", "reason": r }),
        }
    }
}

/// 一次「读 poc → 推导 → 写 k_meta」的完整同步，返回 CLI/MCP 共用的回执体。
///
/// 抽出这一份是为了避免两处调用方（`rtis-search` 的 `sync` 子命令、
/// `rtis-kit` 的 `poc::sync_k_meta`）各自拼回执 —— 两份拼法必然分叉，而分叉的
/// 表现是「库里都对，只是某个调用方少一个字段」，极难发现。
///
/// 回执里含 `ok`，调用方按自己的协议决定是否保留。
pub fn sync_one(conn: &Connection, poc_id: i64) -> serde_json::Value {
    let row = match PocRow::load(conn, poc_id) {
        Ok(Some(r)) => r,
        Ok(None) => return json!({ "ok": false, "error": format!("poc {poc_id} 不存在") }),
        Err(e) => return json!({ "ok": false, "error": format!("读取 poc 失败: {e}") }),
    };
    let level = evidence_level(
        Some(&row.verified_note),
        Some(&row.source_url),
        Some(&row.engagement_id),
    );
    let ntype = normalize_type(Some(&row.kind));
    let lifecycle = lifecycle_for(level, row.verified == 1);
    match sync_k_meta(conn, &row, false) {
        Ok(action) => {
            let mut v = action.to_json(level, ntype, lifecycle);
            if let Some(m) = v.as_object_mut() {
                m.insert("ok".into(), json!(true));
                m.insert("poc_id".into(), json!(poc_id));
                m.insert(
                    "dedup_key".into(),
                    json!(dedup_key(Some(&row.kind), Some(&row.code))),
                );
            }
            v
        }
        Err(e) => json!({ "ok": false, "error": format!("同步失败: {e}") }),
    }
}

/// 人工/审阅侧写入的行用这个 `verification_basis` 标记，自动同步一律跳过。
pub const FROZEN_BASIS: &str = "curated_overlay";

/// 推导目标 `k_meta` 值。
///
/// `existing` 为已有行时按「只降不升」合并：空字段才补，证据等级只在原为
/// `K0`/空 时升级。返回 `(字段 map, 是否需要写库)`。
pub fn build_meta(
    row: &PocRow,
    existing: Option<&serde_json::Map<String, serde_json::Value>>,
) -> serde_json::Map<String, serde_json::Value> {
    let tags = split_tags(Some(&row.tags));
    let level = evidence_level(
        Some(&row.verified_note),
        Some(&row.source_url),
        Some(&row.engagement_id),
    );
    let verified = row.verified == 1;
    let mut meta = serde_json::Map::new();
    meta.insert(
        "original_category".into(),
        json!(format!("poc:{}", row.kind.trim().to_lowercase())),
    );
    meta.insert(
        "normalized_type".into(),
        json!(normalize_type(Some(&row.kind))),
    );
    meta.insert("archetypes".into(), json!(archetypes_from_tags(&tags)));
    meta.insert("technology_tags".into(), json!(Vec::<String>::new()));
    meta.insert("method_tags".into(), json!(tags));
    meta.insert("evidence_level".into(), json!(level));
    meta.insert("lifecycle".into(), json!(lifecycle_for(level, verified)));
    meta.insert(
        "verification_basis".into(),
        json!(if verified {
            "field_observed"
        } else {
            "legacy_claimed"
        }),
    );
    meta.insert(
        "dedup_key".into(),
        json!(dedup_key(Some(&row.kind), Some(&row.code))),
    );

    let Some(cur) = existing else {
        return meta;
    };

    // 已有行：人工 curation 优先，只补空字段
    let mut out = cur.clone();
    for (k, v) in meta.iter() {
        let empty = match out.get(k) {
            None | Some(serde_json::Value::Null) => true,
            Some(serde_json::Value::String(s)) => s.is_empty() || s == "[]",
            _ => false,
        };
        if empty {
            out.insert(k.clone(), v.clone());
        }
    }
    // 证据等级只在原为 K0 / 空 时升级
    let cur_level = out
        .get("evidence_level")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if (cur_level.is_empty() || cur_level == "K0") && level != "K0" {
        out.insert("evidence_level".into(), json!(level));
        out.insert("lifecycle".into(), json!(lifecycle_for(level, verified)));
    }
    out
}

/// 把一条 `poc` 投影进 `k_meta`。
pub fn sync_k_meta(conn: &Connection, row: &PocRow, refresh: bool) -> rusqlite::Result<SyncAction> {
    if !refresh && !is_knowledge_kind(Some(&row.kind)) {
        return Ok(SyncAction::Skipped(format!(
            "kind={} 不属于知识层类型",
            if row.kind.is_empty() {
                "空"
            } else {
                &row.kind
            }
        )));
    }

    let existing = read_meta(conn, row.id)?;

    // 人工审阅过的行是冻结的：overlay 里带证据边界的判断（例如「只有 K0 依据」）
    // 不能被按 verified_note 猜出来的等级覆盖。症状曾经是 overlay 写 K0/Candidate、
    // 回填写成 K3/Field-validated —— 机器把「有人认真判过」的结果升级掉了。
    if !refresh {
        if let Some(cur) = existing.as_ref() {
            if cur.get("verification_basis").and_then(|v| v.as_str()) == Some(FROZEN_BASIS) {
                return Ok(SyncAction::Skipped(format!(
                    "人工审阅行（{FROZEN_BASIS}）不参与自动同步"
                )));
            }
        }
    }

    if let Some(cur) = existing.as_ref() {
        if !refresh {
            let meta = build_meta(row, Some(cur));
            let changed: Vec<String> = meta
                .iter()
                .filter(|(k, v)| cur.get(*k) != Some(*v))
                .map(|(k, _)| k.clone())
                .collect();
            if changed.is_empty() {
                return Ok(SyncAction::Skipped("无变化".into()));
            }
            let sets: Vec<String> = changed.iter().map(|k| format!("{k} = ?")).collect();
            let mut vals: Vec<rusqlite::types::Value> = changed
                .iter()
                .map(|k| json_to_sql(meta.get(k).unwrap_or(&serde_json::Value::Null)))
                .collect();
            vals.push(rusqlite::types::Value::Text(crate::util::now_iso_ms()));
            vals.push(rusqlite::types::Value::Integer(row.id));
            conn.execute(
                &format!(
                    "UPDATE k_meta SET {}, updated_at = ? WHERE knowledge_id = ?",
                    sets.join(", ")
                ),
                rusqlite::params_from_iter(vals),
            )?;
            return Ok(SyncAction::Merged(changed));
        }
    }

    let meta = build_meta(row, existing.as_ref());
    let cols = [
        "original_category",
        "normalized_type",
        "archetypes",
        "technology_tags",
        "method_tags",
        "evidence_level",
        "lifecycle",
        "verification_basis",
        "dedup_key",
    ];
    let mut names: Vec<&str> = vec!["knowledge_id"];
    let mut vals: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Integer(row.id)];
    for c in cols {
        names.push(c);
        vals.push(json_to_sql(meta.get(c).unwrap_or(&serde_json::Value::Null)));
    }
    names.extend(["version", "last_reviewed", "updated_at"]);
    let ver: i64 = existing
        .as_ref()
        .and_then(|m| m.get("version"))
        .and_then(|v| v.as_i64())
        .unwrap_or(1);
    let ts = crate::util::now_iso_ms();
    vals.push(rusqlite::types::Value::Integer(ver));
    vals.push(rusqlite::types::Value::Text(ts.clone()));
    vals.push(rusqlite::types::Value::Text(ts));
    let marks = vec!["?"; names.len()].join(", ");
    conn.execute(
        &format!(
            "INSERT OR REPLACE INTO k_meta ({}) VALUES ({marks})",
            names.join(", ")
        ),
        rusqlite::params_from_iter(vals),
    )?;
    Ok(SyncAction::Inserted)
}

fn json_to_sql(v: &serde_json::Value) -> rusqlite::types::Value {
    match v {
        serde_json::Value::Null => rusqlite::types::Value::Null,
        serde_json::Value::Bool(b) => rusqlite::types::Value::Integer(i64::from(*b)),
        serde_json::Value::Number(n) => n
            .as_i64()
            .map(rusqlite::types::Value::Integer)
            .unwrap_or_else(|| rusqlite::types::Value::Text(n.to_string())),
        serde_json::Value::String(s) => rusqlite::types::Value::Text(s.clone()),
        other => rusqlite::types::Value::Text(other.to_string()),
    }
}

/// 读现有 `k_meta` 行为 JSON map（列名 → 值），供「只降不升」合并用。
fn read_meta(
    conn: &Connection,
    id: i64,
) -> rusqlite::Result<Option<serde_json::Map<String, serde_json::Value>>> {
    let mut stmt = conn.prepare(
        "SELECT original_category, normalized_type, archetypes, technology_tags,
                method_tags, evidence_level, lifecycle, verification_basis, dedup_key, version
           FROM k_meta WHERE knowledge_id = ?1",
    )?;
    let mut rows = stmt.query(params![id])?;
    let Some(r) = rows.next()? else {
        return Ok(None);
    };
    let names = [
        "original_category",
        "normalized_type",
        "archetypes",
        "technology_tags",
        "method_tags",
        "evidence_level",
        "lifecycle",
        "verification_basis",
        "dedup_key",
    ];
    let mut m = serde_json::Map::new();
    for (i, n) in names.iter().enumerate() {
        let v: Option<String> = r.get(i)?;
        m.insert(
            (*n).into(),
            v.map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null),
        );
    }
    let ver: Option<i64> = r.get(9)?;
    m.insert("version".into(), json!(ver.unwrap_or(1)));
    Ok(Some(m))
}

/// 回填：把库里所有应进知识层、但还没 `k_meta` 行的 poc 补上。
///
/// 返回 `(扫描数, 写入数, 跳过数)`。`dry` 为真时只统计不写。
pub fn backfill(conn: &Connection, dry: bool) -> rusqlite::Result<(usize, usize, usize)> {
    let mut stmt = conn.prepare(
        "SELECT p.id FROM poc p
          WHERE lower(COALESCE(p.kind,'')) NOT IN ('template','tool')
            AND NOT EXISTS (SELECT 1 FROM k_meta m WHERE m.knowledge_id = p.id)
          ORDER BY p.id",
    )?;
    let ids: Vec<i64> = stmt
        .query_map([], |r| r.get::<_, i64>(0))?
        .filter_map(std::result::Result::ok)
        .collect();
    let total = ids.len();
    if dry {
        return Ok((total, 0, total));
    }
    let mut written = 0usize;
    let mut skipped = 0usize;
    for id in ids {
        let Some(row) = PocRow::load(conn, id)? else {
            skipped += 1;
            continue;
        };
        match sync_k_meta(conn, &row, false)? {
            SyncAction::Inserted | SyncAction::Merged(_) => written += 1,
            SyncAction::Skipped(_) => skipped += 1,
        }
    }
    Ok((total, written, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE poc (
                id INTEGER PRIMARY KEY, code TEXT, kind TEXT, tags TEXT,
                verified_note TEXT, source_url TEXT, engagement_id TEXT, verified INTEGER);
             CREATE TABLE k_meta (
                knowledge_id INTEGER PRIMARY KEY,
                original_category TEXT,
                normalized_type TEXT NOT NULL DEFAULT 'unknown',
                archetypes TEXT, technology_tags TEXT, method_tags TEXT,
                evidence_level TEXT CHECK (evidence_level IN ('K0','K1','K2','K3','K4')),
                lifecycle TEXT NOT NULL DEFAULT 'Discovered',
                verification_basis TEXT DEFAULT 'legacy_claimed',
                dedup_key TEXT, version INTEGER DEFAULT 1,
                last_reviewed TEXT, updated_at TEXT);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn normalize_type_covers_all_kinds_and_folds_case() {
        assert_eq!(normalize_type(Some("Rule")), "Rule");
        assert_eq!(normalize_type(Some("rule")), "Rule");
        assert_eq!(normalize_type(Some("EXP")), "PoC");
        assert_eq!(normalize_type(Some("exploit")), "PoC");
        assert_eq!(normalize_type(Some("nuclei-template")), "Other");
        assert_eq!(normalize_type(None), "Other");
    }

    #[test]
    fn template_is_not_a_knowledge_kind() {
        // 14000+ nuclei 模板灌进知识层会把 type= 过滤变成噪音
        assert!(!is_knowledge_kind(Some("template")));
        assert!(is_knowledge_kind(Some("Skill")));
        assert!(is_knowledge_kind(Some("case")));
        // 自写的判定脚本与反知识不是批量模板，必须进知识层
        assert!(is_knowledge_kind(Some("poc")));
        assert!(is_knowledge_kind(Some("script")));
        assert!(is_knowledge_kind(Some("")));
    }

    #[test]
    fn concrete_echo_needs_a_reproducible_fact() {
        assert!(has_concrete_echo(Some("curl -I 返回 HTTP/1.1 403")));
        assert!(has_concrete_echo(Some("GET /api/users → 200")));
        assert!(has_concrete_echo(Some("响应体 1,204 字节，回显 admin")));
        assert!(!has_concrete_echo(Some("已确认存在")));
        assert!(!has_concrete_echo(Some("")));
        assert!(!has_concrete_echo(None));
    }

    #[test]
    fn echo_accepts_tools_beyond_the_http_family() {
        // 真实回归样本 900079：ffmpeg 的报错原文就是证据，只列 curl/nmap 会把它判成 K0
        let note = "本机 ffmpeg 实测三条全部被挡：hls 报 Protocol 'http' not on whitelist \
                    'file,crypto,data'；concat 报 Unsafe file name + Operation not permitted";
        assert!(has_concrete_echo(Some(note)));
        assert_eq!(evidence_level(Some(note), None, None), "K2");
        // openssl / nc 这类同样能产出可复现回显
        assert!(has_concrete_echo(Some(
            "openssl s_client 拿到证书 CN=example"
        )));
        assert!(has_concrete_echo(Some("nc -zv 10.0.0.5 6379 报 succeeded")));
    }

    #[test]
    fn quoted_technical_text_counts_but_chatter_does_not() {
        assert!(has_concrete_echo(Some("服务端返回 `Unsafe file name`")));
        assert!(has_concrete_echo(Some("错误是 'Invalid signature'")));
        // 自然语言引号不算证据：要求引号内以字母开头且长度 >= 4
        assert!(!has_concrete_echo(Some("他说'不行'")));
        assert!(!has_concrete_echo(Some("结果'ok'")));
    }

    #[test]
    fn chinese_counts_count_as_concrete() {
        assert!(has_concrete_echo(Some("三条路径全部被挡")));
        assert!(has_concrete_echo(Some("两个接口返回 200")));
        assert!(!has_concrete_echo(Some("已确认存在")));
    }

    #[test]
    fn evidence_level_never_auto_upgrades_to_k4() {
        // 有回显 + 有 engagement → K3；没有 engagement → K2
        assert_eq!(
            evidence_level(Some("nmap 扫到 22/open"), None, Some("eng-1")),
            "K3"
        );
        assert_eq!(evidence_level(Some("nmap 扫到 22/open"), None, None), "K2");
        // 没 note 但有来源 → K1
        assert_eq!(evidence_level(None, Some("https://x/y"), None), "K1");
        // 什么都没有 → K0
        assert_eq!(evidence_level(None, None, None), "K0");
        // 有 note 但不是硬事实 → K0（不是 K1：note 存在说明不是纯来源型）
        assert_eq!(evidence_level(Some("已确认"), None, None), "K0");
    }

    #[test]
    fn lifecycle_matches_evidence() {
        assert_eq!(lifecycle_for("K2", true), "Field-validated");
        assert_eq!(lifecycle_for("K2", false), "Researched");
        assert_eq!(lifecycle_for("K1", false), "Researched");
        assert_eq!(lifecycle_for("K0", true), "Discovered");
        assert_eq!(lifecycle_for("K4", true), "Discovered");
    }

    #[test]
    fn dedup_key_does_not_double_prefix() {
        assert_eq!(dedup_key(Some("rule"), Some("r-1")), "rule:r-1");
        assert_eq!(
            dedup_key(Some("Skill"), Some("skill:hunt-x")),
            "skill:hunt-x"
        );
        assert_eq!(
            dedup_key(Some("skill"), Some("SKILL:hunt-x")),
            "SKILL:hunt-x"
        );
    }

    #[test]
    fn split_tags_dedupes_and_strips_hash() {
        assert_eq!(split_tags(Some("a, b;; #c | a")), vec!["a", "b", "c"]);
        assert_eq!(split_tags(None), Vec::<String>::new());
    }

    #[test]
    fn negative_tag_sets_stop_condition_archetype() {
        let t = vec!["upload".to_string(), "negative".to_string()];
        assert_eq!(archetypes_from_tags(&t), vec!["stop-condition"]);
        let t2 = vec!["sql注入".to_string()];
        assert!(archetypes_from_tags(&t2).is_empty());
    }

    #[test]
    fn insert_writes_expected_row() {
        let conn = db();
        conn.execute(
            "INSERT INTO poc VALUES (1,'c-1','Rule','upload,negative','curl -I 403','','',1)",
            [],
        )
        .unwrap();
        let r = PocRow::load(&conn, 1).unwrap().unwrap();
        let a = sync_k_meta(&conn, &r, false).unwrap();
        assert_eq!(a.as_str(), "inserted");
        let (ty, lv, lc, dk, ar): (String, String, String, String, String) = conn
            .query_row(
                "SELECT normalized_type, evidence_level, lifecycle, dedup_key, archetypes FROM k_meta WHERE knowledge_id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(
            (ty.as_str(), lv.as_str(), lc.as_str(), dk.as_str()),
            ("Rule", "K2", "Field-validated", "rule:c-1")
        );
        assert_eq!(ar, r#"["stop-condition"]"#);
    }

    #[test]
    fn template_kind_is_skipped() {
        let conn = db();
        conn.execute(
            "INSERT INTO poc VALUES (1,'c-1','template','','','','',1)",
            [],
        )
        .unwrap();
        let r = PocRow::load(&conn, 1).unwrap().unwrap();
        match sync_k_meta(&conn, &r, false).unwrap() {
            SyncAction::Skipped(reason) => assert!(reason.contains("不属于知识层")),
            other => panic!("应跳过 template，实际 {other:?}"),
        }
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM k_meta", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn existing_curation_is_not_downgraded() {
        let conn = db();
        // 人工标成 K4 + Verified，真实 poc 是 K2 —— 同步不许把它拉下来（只降不升的镜像面：
        // 也不许机器把人的升级“纠正”回去，那会让 curation 白做）
        conn.execute(
            "INSERT INTO k_meta (knowledge_id, normalized_type, evidence_level, lifecycle, dedup_key)
             VALUES (1,'Rule','K4','Verified','rule:c-1')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO poc VALUES (1,'c-1','Rule','','curl -I 403','','',1)",
            [],
        )
        .unwrap();
        let r = PocRow::load(&conn, 1).unwrap().unwrap();
        let a = sync_k_meta(&conn, &r, false).unwrap();
        // 空字段会被补（archetypes/method_tags/basis），但证据等级与生命周期不许被拉回 K2
        match &a {
            SyncAction::Merged(fields) => {
                assert!(
                    !fields.contains(&"evidence_level".to_string()),
                    "不许把 K4 降成 K2"
                );
                assert!(
                    !fields.contains(&"lifecycle".to_string()),
                    "不许把 Verified 降成 Field-validated"
                );
            }
            other => panic!("应 merged 补空字段，实际 {other:?}"),
        }
        let (lv, lc): (String, String) = conn
            .query_row(
                "SELECT evidence_level, lifecycle FROM k_meta WHERE knowledge_id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((lv.as_str(), lc.as_str()), ("K4", "Verified"));
    }

    #[test]
    fn empty_fields_are_filled_but_nonempty_kept() {
        let conn = db();
        // archetypes 空、original_category 已有人工值
        conn.execute(
            "INSERT INTO k_meta (knowledge_id, original_category, normalized_type, archetypes, method_tags, evidence_level, lifecycle, dedup_key)
             VALUES (1,'人工:自定义','Rule','[]','','K0','Discovered','rule:c-1')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO poc VALUES (1,'c-1','Rule','upload,negative','curl -I 403','','',1)",
            [],
        )
        .unwrap();
        let r = PocRow::load(&conn, 1).unwrap().unwrap();
        let a = sync_k_meta(&conn, &r, false).unwrap();
        // K0 → K2 允许升级；空 archetypes 被补
        match a {
            SyncAction::Merged(f) => {
                assert!(f.contains(&"evidence_level".to_string()));
                assert!(f.contains(&"archetypes".to_string()));
                assert!(
                    !f.contains(&"original_category".to_string()),
                    "人工值不该被覆盖"
                );
            }
            other => panic!("应 merged，实际 {other:?}"),
        }
        let (cat, lv, lc): (String, String, String) = conn
            .query_row(
                "SELECT original_category, evidence_level, lifecycle FROM k_meta WHERE knowledge_id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (cat.as_str(), lv.as_str(), lc.as_str()),
            ("人工:自定义", "K2", "Field-validated")
        );
    }

    #[test]
    fn backfill_picks_only_missing_knowledge_rows() {
        let conn = db();
        conn.execute_batch(
            "INSERT INTO poc VALUES (1,'a','Rule','','','','',1);
             INSERT INTO poc VALUES (2,'b','template','','','','',1);
             INSERT INTO poc VALUES (3,'c','skill','','','','',1);
             INSERT INTO poc VALUES (4,'d','Case','','','','',1);
             INSERT INTO k_meta (knowledge_id, normalized_type, evidence_level, lifecycle) VALUES (4,'Case','K0','Discovered');",
        )
        .unwrap();
        let (total, written, skipped) = backfill(&conn, false).unwrap();
        assert_eq!(total, 2, "只该扫 Rule 与 skill（template 不进、Case 已有）");
        assert_eq!(written, 2);
        assert_eq!(skipped, 0);
        // 幂等
        let (total2, written2, _) = backfill(&conn, false).unwrap();
        assert_eq!((total2, written2), (0, 0));
    }

    #[test]
    fn backfill_dry_run_writes_nothing() {
        let conn = db();
        conn.execute("INSERT INTO poc VALUES (1,'a','Rule','','','','',1)", [])
            .unwrap();
        let (total, written, dry_skipped) = backfill(&conn, true).unwrap();
        assert_eq!((total, written, dry_skipped), (1, 0, 1));
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM k_meta", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn missing_engagement_column_is_tolerated() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE poc (id INTEGER PRIMARY KEY, code TEXT, kind TEXT, tags TEXT,
                               verified_note TEXT, source_url TEXT, verified INTEGER);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO poc VALUES (1,'c','Rule','','nmap 22/open','',1)",
            [],
        )
        .unwrap();
        let r = PocRow::load(&conn, 1).unwrap().unwrap();
        assert_eq!(r.engagement_id, "");
        assert_eq!(evidence_level(Some(&r.verified_note), None, None), "K2");
    }
}
