//! 知识治理闭环（P2-7）—— 让「反知识」不再依赖人想起来才写。
//!
//! # 要解决的问题
//!
//! 实测（2026-12-02）：`k_proposal` 三个半月只有 1 条（KP-001，2026-11-02 就已 merged），
//! 而 `poc` 里明写着「反知识 / 证否 / 停止条件」的条目有 6 条**完全没有对应的 k_negative 行**。
//! 也就是说：知识写进去了，但「这条不能推出什么」这一半丢在了正文里，检索时用不上
//! ——`rtis_knowledge action=negative` 查不到它，下一个人还会重踩同一个坑。
//!
//! 根因不是懒，是**没有触发点**。写一条 POC 时人的注意力在「我发现了什么」，
//! 不会顺手再写一遍「这不能说明什么」；而那恰恰是最容易忘、也最值钱的一半。
//!
//! # 闭环的形态
//!
//! ```text
//! scan_gaps  ──► propose ──► list_proposals ──► review(approve) ──► k_negative
//!   (扫描)        (落 k_proposal)   (人/agent 看)      (复核)          (生效)
//! ```
//!
//! 每一步都是幂等的：同一个缺口重复 propose 不会再插一条（按 `dedup_key` 去重），
//! 同一份提议重复 approve 不会重复写 k_negative（先查后插）。
//!
//! # 为什么「提议」和「落库」要分开
//!
//! 直接扫描完就写 k_negative 等于让机器自己认定什么算反知识 —— 而反知识的质量要求
//! 比普通知识更高（写错一条会永久挡住一条真实攻击路径）。所以中间必须有一步人工/
//! agent 复核，`k_proposal` 就是那一步的载体：它有 `status`、`reviewer`、`review_note`，
//! 谁批的、什么时候批的、批的理由，都留痕。
//!
//! 这也符合 `curation/README.md` 的纪律：AI curation 不得自我升级到 Verified。
//! 本模块只负责**把缺口摆到台面上并预填好**，不替人下结论。

use std::collections::BTreeMap;

use rusqlite::{params, Connection};
use serde_json::{json, Value};

/// 反知识信号词。出现在 title / tags / verified_note 任一列即视为「这条含反知识语义」。
///
/// 之所以用一小组显式词而不是「语义相似度」：误判成本不对称——漏一条只是少一条提醒，
/// 误判一条会让复核者去读一篇其实没反知识的条目。显式词表可以逐条解释，也方便加词。
pub const NEGATIVE_SIGNALS: [&str; 8] = [
    "反知识",
    "证否",
    "不能推出",
    "停止条件",
    "false-positive",
    "false_positive",
    "误报",
    "假阳性",
];

/// 一个「写了反知识语义但没有 k_negative 行」的缺口。
#[derive(Debug, Clone, PartialEq)]
pub struct Gap {
    pub poc_id: i64,
    pub code: String,
    pub title: String,
    /// 命中的信号词（解释「为什么把它算成缺口」）。
    pub signal: String,
    /// 预填的 `do_not_conclude`（去掉「反知识 ·」这类前缀后的主题句）。
    pub do_not_conclude: String,
    /// 是否已经有 pending 的提议（有则 propose 会跳过）。
    pub has_open_proposal: bool,
}

/// 扫描缺口：含反知识语义、但 `k_negative` 里没有对应知识的 poc 条目。
///
/// 排序按 id 升序（老的先补），便于分批处理。
pub fn scan_gaps(conn: &Connection) -> rusqlite::Result<Vec<Gap>> {
    // 一次扫出候选，信号判定放在 Rust 里做：SQL 里 OR 八次 LIKE 既难读也难加词。
    let mut stmt = conn.prepare(
        "SELECT id, COALESCE(code,''), COALESCE(title,''),
                COALESCE(tags,''), COALESCE(verified_note,'')
           FROM poc
          WHERE id NOT IN (SELECT knowledge_id FROM k_negative)
          ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;

    // 已开出的 pending 提议：用于标记 has_open_proposal，避免重复 propose。
    let mut open: BTreeMap<String, ()> = BTreeMap::new();
    if let Ok(mut s) = conn.prepare("SELECT dedup_key FROM k_proposal WHERE status = 'pending'") {
        if let Ok(it) = s.query_map([], |r| r.get::<_, String>(0)) {
            for k in it.flatten() {
                open.insert(k, ());
            }
        }
    }

    let mut out = Vec::new();
    for row in rows {
        let (poc_id, code, title, tags, note) = row?;
        let hay = format!("{title}\n{tags}\n{note}").to_lowercase();
        let signal = match NEGATIVE_SIGNALS
            .iter()
            .find(|w| hay.contains(&w.to_lowercase()))
        {
            Some(w) => *w,
            None => continue,
        };
        out.push(Gap {
            poc_id,
            code: code.clone(),
            title: title.clone(),
            signal: signal.to_string(),
            do_not_conclude: extract_claim(&title, &note),
            has_open_proposal: open.contains_key(&dedup_key(poc_id, &code)),
        });
    }
    Ok(out)
}

/// 提议的去重键：绑定 poc id，**不绑标题**——标题会被编辑，id 不会。
pub fn dedup_key(poc_id: i64, code: &str) -> String {
    if code.is_empty() {
        format!("negative-gap:{poc_id}")
    } else {
        format!("negative-gap:{poc_id}:{code}")
    }
}

/// 从标题/验证记录里抽一句「不能推出什么」。
///
/// 形态上尽量得到「A ⇒ B 不成立」这样的可读句子，因为这句话会直接进
/// `k_negative.do_not_conclude`，将来被 `rtis_knowledge action=negative` 原样展示给
/// 下一个使用者。抽不出来时退化成标题本身 —— 宁可粗糙也不要空。
fn extract_claim(title: &str, note: &str) -> String {
    // 去掉「反知识 ·」「反知识：」「反知识: 」这类前缀，它们对读者没有信息量。
    let mut t = title.trim();
    for p in ["反知识 · ", "反知识·", "反知识：", "反知识: ", "反知识 "] {
        if let Some(rest) = t.strip_prefix(p) {
            t = rest.trim();
            break;
        }
    }
    if !t.is_empty() {
        return t.to_string();
    }
    // 标题空（罕见）：退到验证记录的第一句。
    note.split(['。', '\n', '.'])
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .unwrap_or("（待补：这条不能推出什么）")
        .to_string()
}

/// 把缺口写成 `k_proposal`（status=pending），等复核。
///
/// 返回 `(新建数, 跳过数)`。跳过的是「已有 pending 提议」或「k_negative 已存在」的，
/// 所以这个函数可以放进定时任务反复跑。
pub fn propose(conn: &Connection, run_id: &str, now: &str) -> rusqlite::Result<(usize, usize)> {
    let gaps = scan_gaps(conn)?;
    let mut created = 0usize;
    let mut skipped = 0usize;
    for g in gaps {
        if g.has_open_proposal {
            skipped += 1;
            continue;
        }
        let key = dedup_key(g.poc_id, &g.code);
        // 同一 knowledge_id 若已经被驳回，不再反复提（驳回是人的决定，机器不该翻案）。
        let rejected: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM k_proposal WHERE dedup_key = ?1 AND status = 'rejected'",
                params![key],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if rejected > 0 {
            skipped += 1;
            continue;
        }
        let id = format!("KP-{}-{:03}", now.get(0..4).unwrap_or("0000"), g.poc_id);
        let inserted = conn.execute(
            "INSERT OR IGNORE INTO k_proposal
               (id, from_run, type, title, claim, dedup_key, sources_json,
                evidence_level, status, created_at)
             VALUES (?1, ?2, 'negative', ?3, ?4, ?5, ?6, 'K2', 'pending', ?7)",
            params![
                id,
                run_id,
                format!("补一条反知识：{}", g.do_not_conclude),
                g.do_not_conclude,
                key,
                json!({ "poc_id": g.poc_id, "code": g.code, "signal": g.signal }).to_string(),
                now,
            ],
        )?;
        if inserted > 0 {
            created += 1;
        } else {
            skipped += 1;
        }
    }
    Ok((created, skipped))
}

/// 列提议。`status` 传空串表示全部。
pub fn list_proposals(
    conn: &Connection,
    status: &str,
    limit: usize,
) -> rusqlite::Result<Vec<Value>> {
    let limit = limit.clamp(1, 500) as i64;
    let mut out = Vec::new();
    let map = |r: &rusqlite::Row<'_>| -> rusqlite::Result<Value> {
        Ok(json!({
            "id": r.get::<_, String>(0)?,
            "type": r.get::<_, String>(1)?,
            "title": r.get::<_, String>(2)?,
            "claim": r.get::<_, String>(3)?,
            "status": r.get::<_, String>(4)?,
            "evidence_level": r.get::<_, String>(5)?,
            "reviewer": r.get::<_, Option<String>>(6)?,
            "review_note": r.get::<_, Option<String>>(7)?,
            "created_at": r.get::<_, String>(8)?,
            "sources": r.get::<_, String>(9)?,
        }))
    };
    if status.is_empty() {
        let mut stmt = conn.prepare(
            "SELECT id, type, title, claim, status, evidence_level, reviewer, review_note, created_at, sources_json
               FROM k_proposal ORDER BY created_at DESC, id DESC LIMIT ?1",
        )?;
        for r in stmt.query_map(params![limit], map)? {
            out.push(r?);
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT id, type, title, claim, status, evidence_level, reviewer, review_note, created_at, sources_json
               FROM k_proposal WHERE status = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2",
        )?;
        for r in stmt.query_map(params![status, limit], map)? {
            out.push(r?);
        }
    }
    Ok(out)
}

/// 复核结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewOutcome {
    pub id: String,
    pub status: String,
    /// approve 后是否真的写入了 k_negative（已存在则为 false）。
    pub negative_written: bool,
    pub knowledge_id: Option<i64>,
}

/// 复核一条提议：`approve` 落 `k_negative`，`reject` 只改状态留痕。
///
/// `decision` 接受 `approve` / `approved` / `reject` / `rejected`（大小写不敏感），
/// 其余值直接报错 —— 静默接受拼错的决策会让「批了但没落库」看起来像成功。
pub fn review(
    conn: &Connection,
    proposal_id: &str,
    decision: &str,
    reviewer: &str,
    note: &str,
    now: &str,
) -> rusqlite::Result<ReviewOutcome> {
    let d = decision.trim().to_lowercase();
    let (status, approve) = match d.as_str() {
        "approve" | "approved" => ("approved", true),
        "reject" | "rejected" => ("rejected", false),
        _ => {
            return Err(rusqlite::Error::InvalidParameterName(format!(
                "decision 必须是 approve/reject，收到 {decision:?}"
            )))
        }
    };
    let (claim, sources, cur): (String, String, String) = conn.query_row(
        "SELECT claim, sources_json, status FROM k_proposal WHERE id = ?1",
        params![proposal_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if cur == "approved" || cur == "merged" {
        // 已批过：幂等返回，不重复写 k_negative，也不覆盖原来的复核意见。
        let kid = serde_json::from_str::<Value>(&sources)
            .ok()
            .and_then(|v| v["poc_id"].as_i64());
        return Ok(ReviewOutcome {
            id: proposal_id.to_string(),
            status: cur,
            negative_written: false,
            knowledge_id: kid,
        });
    }

    let poc_id = serde_json::from_str::<Value>(&sources)
        .ok()
        .and_then(|v| v["poc_id"].as_i64());

    let mut written = false;
    if approve {
        if let Some(kid) = poc_id {
            // 先查后插：同一 knowledge_id 只允许一条反知识（表上没有唯一约束，
            // 靠这里保证；否则 approve 两次会出现两条互相矛盾的 do_not_conclude）。
            let exists: i64 = conn.query_row(
                "SELECT COUNT(*) FROM k_negative WHERE knowledge_id = ?1",
                params![kid],
                |r| r.get(0),
            )?;
            if exists == 0 {
                conn.execute(
                    "INSERT INTO k_negative (knowledge_id, do_not_conclude, false_positive_cases,
                                             known_failures, stop_conditions, not_applicable_when)
                     VALUES (?1, ?2, ?3, NULL, NULL, NULL)",
                    params![
                        kid,
                        claim,
                        format!("来源：k_proposal {}（复核人 {}）", proposal_id, reviewer)
                    ],
                )?;
                written = true;
            }
        }
    }

    conn.execute(
        "UPDATE k_proposal SET status = ?1, reviewer = ?2, reviewed_at = ?3, review_note = ?4
          WHERE id = ?5",
        params![status, reviewer, now, note, proposal_id],
    )?;

    Ok(ReviewOutcome {
        id: proposal_id.to_string(),
        status: status.to_string(),
        negative_written: written,
        knowledge_id: poc_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema(conn: &Connection) {
        conn.execute_batch(
            "CREATE TABLE poc (
                id INTEGER PRIMARY KEY, code TEXT, title TEXT, tags TEXT, verified_note TEXT);
             CREATE TABLE k_negative (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                knowledge_id INTEGER NOT NULL,
                do_not_conclude TEXT NOT NULL,
                false_positive_cases TEXT, known_failures TEXT,
                stop_conditions TEXT, not_applicable_when TEXT);
             CREATE TABLE k_proposal (
                id TEXT PRIMARY KEY, from_run TEXT NOT NULL, type TEXT NOT NULL,
                title TEXT NOT NULL, claim TEXT NOT NULL, dedup_key TEXT NOT NULL,
                sources_json TEXT NOT NULL, evidence_level TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'pending',
                reviewer TEXT, reviewed_at TEXT, review_note TEXT,
                created_at TEXT NOT NULL);",
        )
        .unwrap();
    }

    fn seed(conn: &Connection) {
        conn.execute_batch(
            "INSERT INTO poc (id, code, title, tags, verified_note) VALUES
               (1, 'r-1', '反知识 · CDN 前置域名端口扫描全是假阳性', 'cdn,negative', ''),
               (2, 'r-2', '普通 SQL 注入', 'sqli', ''),
               (3, 'r-3', '某站点 502 不证明 SSRF', '', '实测三条路径均被白名单挡住，不能推出可以打内网'),
               (4, 'r-4', '已经写过反知识的条目', '反知识', '');",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO k_negative (knowledge_id, do_not_conclude) VALUES (4, '已有')",
            [],
        )
        .unwrap();
    }

    #[test]
    fn scan_finds_only_entries_with_signal_and_no_negative() {
        let conn = Connection::open_in_memory().unwrap();
        schema(&conn);
        seed(&conn);
        let gaps = scan_gaps(&conn).unwrap();
        let ids: Vec<i64> = gaps.iter().map(|g| g.poc_id).collect();
        // 1 = 标题有反知识；3 = 验证记录里有「不能推出」；2 无信号；4 已有 k_negative。
        assert_eq!(ids, vec![1, 3]);
    }

    #[test]
    fn scan_strips_prefix_for_claim() {
        let conn = Connection::open_in_memory().unwrap();
        schema(&conn);
        seed(&conn);
        let gaps = scan_gaps(&conn).unwrap();
        // 「反知识 · 」这类前缀对读者没有信息量，剥掉
        assert_eq!(gaps[0].do_not_conclude, "CDN 前置域名端口扫描全是假阳性");
        // 信号来自 verified_note、标题本身已是完整判据时，标题优先——
        // 标题是这条知识被人记住的形态，「某站点 502 不证明 SSRF」比正文第一句更适合
        // 原样展示给下一个使用者。
        assert_eq!(gaps[1].do_not_conclude, "某站点 502 不证明 SSRF");
    }

    #[test]
    fn empty_title_falls_back_to_verified_note() {
        let conn = Connection::open_in_memory().unwrap();
        schema(&conn);
        conn.execute(
            "INSERT INTO poc (id, code, title, tags, verified_note)
             VALUES (9, 'r-9', '', 'negative', '三条路径都被白名单挡住。不能推出可打内网。')",
            [],
        )
        .unwrap();
        let gaps = scan_gaps(&conn).unwrap();
        assert_eq!(gaps[0].do_not_conclude, "三条路径都被白名单挡住");
    }

    #[test]
    fn propose_is_idempotent_and_marks_open() {
        let conn = Connection::open_in_memory().unwrap();
        schema(&conn);
        seed(&conn);
        let (c1, s1) = propose(&conn, "run-a", "2026-12-02T00:00:00Z").unwrap();
        assert_eq!((c1, s1), (2, 0));
        // 再跑：两条都已有 pending 提议 → 全部跳过
        let (c2, s2) = propose(&conn, "run-a", "2026-12-02T00:00:01Z").unwrap();
        assert_eq!((c2, s2), (0, 2));
        let gaps = scan_gaps(&conn).unwrap();
        assert!(gaps.iter().all(|g| g.has_open_proposal));
    }

    #[test]
    fn approve_writes_negative_once() {
        let conn = Connection::open_in_memory().unwrap();
        schema(&conn);
        seed(&conn);
        propose(&conn, "run-a", "2026-12-02T00:00:00Z").unwrap();
        let list = list_proposals(&conn, "pending", 10).unwrap();
        assert_eq!(list.len(), 2);
        let pid = list[0]["id"].as_str().unwrap().to_string();

        let o = review(
            &conn,
            &pid,
            "approve",
            "架构师",
            "复核通过",
            "2026-12-02T01:00:00Z",
        )
        .unwrap();
        assert!(o.negative_written);
        let kid = o.knowledge_id.unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM k_negative WHERE knowledge_id = ?1",
                params![kid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);

        // 重复 approve：幂等，不写第二条，也不改复核意见
        let o2 = review(
            &conn,
            &pid,
            "approve",
            "别人",
            "又批一次",
            "2026-12-02T02:00:00Z",
        )
        .unwrap();
        assert!(!o2.negative_written);
        let n2: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM k_negative WHERE knowledge_id = ?1",
                params![kid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n2, 1);
        let reviewer: String = conn
            .query_row(
                "SELECT reviewer FROM k_proposal WHERE id = ?1",
                params![pid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(reviewer, "架构师");
    }

    #[test]
    fn reject_keeps_gap_but_does_not_repropose() {
        let conn = Connection::open_in_memory().unwrap();
        schema(&conn);
        seed(&conn);
        propose(&conn, "run-a", "2026-12-02T00:00:00Z").unwrap();
        let list = list_proposals(&conn, "pending", 10).unwrap();
        let pid = list[0]["id"].as_str().unwrap().to_string();
        let o = review(
            &conn,
            &pid,
            "reject",
            "架构师",
            "这条不算反知识",
            "2026-12-02T01:00:00Z",
        )
        .unwrap();
        assert_eq!(o.status, "rejected");
        assert!(!o.negative_written);
        // 缺口仍在（没写 k_negative），但已驳回 → 不再自动提议
        let gaps = scan_gaps(&conn).unwrap();
        assert_eq!(gaps.len(), 2);
        let (created, skipped) = propose(&conn, "run-b", "2026-12-02T03:00:00Z").unwrap();
        assert_eq!((created, skipped), (0, 2));
    }

    #[test]
    fn bad_decision_is_an_error_not_a_silent_success() {
        let conn = Connection::open_in_memory().unwrap();
        schema(&conn);
        seed(&conn);
        propose(&conn, "run-a", "2026-12-02T00:00:00Z").unwrap();
        let pid = list_proposals(&conn, "pending", 1).unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let e = review(&conn, &pid, "aprove", "x", "", "2026-12-02T01:00:00Z");
        assert!(
            e.is_err(),
            "拼错的决策必须报错，否则「批了但没落库」看起来像成功"
        );
    }

    #[test]
    fn list_filters_by_status() {
        let conn = Connection::open_in_memory().unwrap();
        schema(&conn);
        seed(&conn);
        propose(&conn, "run-a", "2026-12-02T00:00:00Z").unwrap();
        let pid = list_proposals(&conn, "pending", 1).unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        review(&conn, &pid, "approve", "a", "", "2026-12-02T01:00:00Z").unwrap();
        assert_eq!(list_proposals(&conn, "approved", 10).unwrap().len(), 1);
        assert_eq!(list_proposals(&conn, "pending", 10).unwrap().len(), 1);
        assert_eq!(list_proposals(&conn, "", 10).unwrap().len(), 2);
    }
}
