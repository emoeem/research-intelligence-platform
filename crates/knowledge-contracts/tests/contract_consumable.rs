//! F2 验收 a2 的独立可调用测试：证明 L1 契约可被「不引入安全业务代码」的
//! 外部消费者实现与调用。
//!
//! 这里用纯 `std::sync::Mutex` + `std::collections::HashMap` 做内存 mock，
//! 实现 [`knowledge_contracts::knowledge_store::KnowledgeStore`] trait，并
//! 完整走一遍 create → get → update → list → delete。整个过程只依赖
//! `knowledge-contracts` + `serde_json`，不触碰任何上层引擎 / 存储 / 编排代码。
//!
//! 运行：`cargo test -p knowledge-contracts --test contract_consumable`

use std::collections::HashMap;
use std::sync::Mutex;

use knowledge_contracts::error::ContractError;
use knowledge_contracts::knowledge_store::KnowledgeStore;
use serde_json::json;

/// 内存 mock：`kc-` 前缀 id 单调递增，卡以 JSON 存 HashMap。
struct InMemoryStore {
    next: Mutex<u64>,
    cards: Mutex<HashMap<String, serde_json::Value>>,
}

impl InMemoryStore {
    fn new() -> Self {
        Self {
            next: Mutex::new(0),
            cards: Mutex::new(HashMap::new()),
        }
    }
}

impl KnowledgeStore for InMemoryStore {
    fn create(&self, card: &serde_json::Value) -> Result<String, ContractError> {
        let mut next = self.next.lock().unwrap();
        *next += 1;
        let id = format!("kc-{next}");
        self.cards.lock().unwrap().insert(id.clone(), card.clone());
        Ok(id)
    }

    fn get(&self, id: &str) -> Result<serde_json::Value, ContractError> {
        self.cards
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| ContractError::NotFound {
                module: "knowledge-store",
                id: id.to_string(),
            })
    }

    fn update(
        &self,
        id: &str,
        patch: &serde_json::Value,
    ) -> Result<serde_json::Value, ContractError> {
        let mut cards = self.cards.lock().unwrap();
        let card = cards.get_mut(id).ok_or_else(|| ContractError::NotFound {
            module: "knowledge-store",
            id: id.to_string(),
        })?;
        // 浅合并：patch 里的字段覆盖，其余保留（契约只约「部分字段合并」语义）。
        if let (Some(base), Some(p)) = (card.as_object_mut(), patch.as_object()) {
            for (k, v) in p {
                base.insert(k.clone(), v.clone());
            }
        }
        Ok(card.clone())
    }

    fn list(&self, filter: &serde_json::Value) -> Result<Vec<serde_json::Value>, ContractError> {
        // mock 只支持 `{"kind": "..."}` 的按 kind 过滤；空 filter 返回全部。
        let kind = filter.get("kind").and_then(|v| v.as_str());
        let cards = self.cards.lock().unwrap();
        Ok(cards
            .values()
            .filter(|c| match kind {
                None => true,
                Some(k) => c.get("kind").and_then(|v| v.as_str()) == Some(k),
            })
            .cloned()
            .collect())
    }

    fn delete(&self, id: &str) -> Result<(), ContractError> {
        self.cards
            .lock()
            .unwrap()
            .remove(id)
            .map(|_| ())
            .ok_or_else(|| ContractError::NotFound {
                module: "knowledge-store",
                id: id.to_string(),
            })
    }
}

#[test]
fn knowledge_store_contract_is_consumable_without_business_code() {
    let store = InMemoryStore::new();

    // create
    let id = store
        .create(&json!({
            "kind": "vuln",
            "title": "测试知识卡",
            "content": "仅证明契约可被调用",
        }))
        .expect("create 成功");
    assert!(id.starts_with("kc-"), "id 前缀应为 kc-，得到 {id}");

    // get
    let card = store.get(&id).expect("get 成功");
    assert_eq!(card["title"], "测试知识卡");

    // update（部分字段合并：只改 title，content 保留）
    let updated = store
        .update(&id, &json!({"title": "已更新的知识卡"}))
        .expect("update 成功");
    assert_eq!(updated["title"], "已更新的知识卡");
    assert_eq!(
        updated["content"], "仅证明契约可被调用",
        "未 patch 字段应保留"
    );

    // list（按 kind 过滤）
    store
        .create(&json!({"kind": "vuln", "title": "第二张"}))
        .expect("第二条 create");
    store
        .create(&json!({"kind": "tool", "title": "非 vuln"}))
        .expect("第三条 create");
    let vulns = store.list(&json!({"kind": "vuln"})).expect("list 成功");
    assert_eq!(vulns.len(), 2, "kind=vuln 应命中 2 张");

    // delete
    store.delete(&id).expect("delete 成功");
    assert!(
        matches!(store.get(&id), Err(ContractError::NotFound { .. })),
        "删除后 get 应 NotFound"
    );
}

#[test]
fn not_found_is_typed_contract_error() {
    let store = InMemoryStore::new();
    let err = store.get("kc-不存在").unwrap_err();
    match err {
        ContractError::NotFound { module, id } => {
            assert_eq!(module, "knowledge-store");
            assert_eq!(id, "kc-不存在");
        }
        other => panic!("期望 NotFound，得到 {other:?}"),
    }
}
