//! 同义词概念组：把「同一个意思的不同写法」折叠成一个检索组。
//!
//! ## 为什么需要它
//!
//! jieba 把 `文件上传绕过 getshell` 切成 `文件|上传|绕过|getshell`，而目标条目 900080
//! 的标题是「图片上传点能否落 webshell…」。两边**没有一个共同词元**（`webshell` ≠
//! `getshell`、`图片上传` ≠ `文件上传`），任何纯词元匹配都召不回它。
//!
//! ## 纪律：概念组只做召回合并，不降低相关性门槛
//!
//! 一个概念组展开成「该概念全部写法的 OR」。它在查询里占**一个**组位，因此在
//! `minimum_should_match` 里只顶一条——不会因为同义词多就把分母撑大，也不会因为
//! 同义词多就让无关文档更容易过闸。组内多写法只是「这条组被满足」的多条路径。
//!
//! 这一点是早期实现踩过的坑：把同义词展开成独立词元后，分母从 4 涨到 6，反而更难命中。
//!
//! ## 数据来源
//!
//! `synonyms.json`（人工维护，带 `_discipline` 说明）。缺失时退化为「每个词元自成一
//! 组」——功能不减，只是没有概念合并。

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

use crate::tokenize::segment;

/// 一个检索组：名字（概念名或词元本身）+ 该组全部写法的分词短语。
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// 概念名（`upload`）或词元本身（`getshell`）。
    pub name: String,
    /// 每个写法分词后的短语，如 `["图片 上传", "upload", "附件 上传"]`。
    /// 分词后可能为空（纯标点写法），加载时已过滤。
    pub phrases: Vec<String>,
}

impl Group {
    /// FTS5 匹配子句：组内各写法 OR。
    fn match_expr(&self) -> String {
        self.phrases
            .iter()
            .map(|p| format!("\"{}\"", p.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" OR ")
    }
}

/// 同义词表：写法 → 概念名集合。
#[derive(Debug, Default, Clone)]
pub struct Synonyms {
    /// 小写写法 → 概念名。一个写法可能属于多个概念（`shell` 既属 webshell 也属 rce）。
    form_to_concepts: BTreeMap<String, BTreeSet<String>>,
    /// 概念名 → 全部写法（原始大小写，加载时统一小写后分词）。
    concept_forms: BTreeMap<String, BTreeSet<String>>,
}

impl Synonyms {
    /// 从 JSON 文件加载；文件缺失或格式异常时返回空表（调用方退化处理）。
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        Self::from_json_str(&text)
    }

    /// 从 JSON 文本加载。顶层是 `{概念名: [写法...]}`，`_` 开头的是元数据键。
    pub fn from_json_str(text: &str) -> Self {
        let mut syn = Self::default();
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) else {
            return syn;
        };
        for (concept, forms) in map {
            if concept.starts_with('_') {
                continue;
            }
            let Some(arr) = forms.as_array() else {
                continue;
            };
            for form in arr {
                let Some(form) = form.as_str() else { continue };
                let key = form.trim().to_lowercase();
                if key.is_empty() {
                    continue;
                }
                syn.form_to_concepts
                    .entry(key.clone())
                    .or_default()
                    .insert(concept.clone());
                syn.concept_forms
                    .entry(concept.clone())
                    .or_default()
                    .insert(key);
            }
        }
        syn
    }

    pub fn is_empty(&self) -> bool {
        self.form_to_concepts.is_empty()
    }

    /// 词元属于哪些概念：先精确命中，再退化为「词元包含某写法」。
    ///
    /// 为什么允许包含匹配：jieba 会把 `文件上传` 切成 `文件|上传`，而表里有 `文件上传`
    /// 这个写法——只有包含关系能把 `文件` 归到 `upload` 概念里。
    /// 用「写法长度 ≥2」挡掉单字噪声（`链`、`机` 这类不该靠包含关系乱归类）。
    fn concepts_of(&self, term: &str) -> BTreeSet<String> {
        if let Some(cs) = self.form_to_concepts.get(term) {
            return cs.clone();
        }
        let mut hits = BTreeSet::new();
        let term_len = term.chars().count();
        for (form, concepts) in &self.form_to_concepts {
            let form_len = form.chars().count();
            // 双向包含：`webshell` 含 `shell`（写法被词元包含），
            // `图片上传` 含 `图片`（词元被写法包含）——两种都是同一概念的写法。
            // 守卫加在**较短的一方**：任一方向都要求较短方 ≥2 字，
            // 否则单字写法（`链`）会把 `链路`/`链上` 全部吞掉，粒度崩掉。
            let overlap = if term_len >= form_len {
                form_len >= 2 && term.contains(form.as_str())
            } else {
                term_len >= 2 && form.contains(term)
            };
            if overlap {
                hits.extend(concepts.iter().cloned());
            }
        }
        hits
    }

    /// 概念的全部写法（未分词）。
    fn forms_of(&self, concept: &str) -> BTreeSet<String> {
        self.concept_forms.get(concept).cloned().unwrap_or_default()
    }
}

/// 把查询切成检索组。
///
/// 每个 jieba 词元先尝试归入概念组（同名概念合并成一组、写法取并集），归不进去的
/// 词元自成一个单写法组。返回顺序按词元首次出现，便于输出可读。
pub fn build_groups(query: &str, syn: &Synonyms) -> Vec<Group> {
    let terms = crate::tokenize::query_terms(query);
    if terms.is_empty() {
        return Vec::new();
    }

    // 概念名 → 写法集合；顺序用 Vec 保留首次出现次序
    let mut order: Vec<String> = Vec::new();
    let mut by_name: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for term in &terms {
        let concepts = if syn.is_empty() {
            BTreeSet::new()
        } else {
            syn.concepts_of(term)
        };
        if concepts.is_empty() {
            if !by_name.contains_key(term) {
                order.push(term.clone());
            }
            by_name
                .entry(term.clone())
                .or_default()
                .insert(term.clone());
        } else {
            for concept in concepts {
                if !by_name.contains_key(&concept) {
                    order.push(concept.clone());
                }
                let forms = syn.forms_of(&concept);
                by_name.entry(concept).or_default().extend(forms);
            }
        }
    }

    order
        .into_iter()
        .filter_map(|name| {
            let forms = by_name.remove(&name)?;
            let phrases: BTreeSet<String> = forms
                .iter()
                .map(|f| segment(f))
                .filter(|s| !s.is_empty())
                .collect();
            if phrases.is_empty() {
                return None;
            }
            Some(Group {
                name,
                phrases: phrases.into_iter().collect(),
            })
        })
        .collect()
}

/// 组的 FTS 匹配子句（`"a" OR "b"`）。
pub use self::group_expr::expr_of;

mod group_expr {
    use super::Group;

    pub fn expr_of(g: &Group) -> String {
        g.match_expr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "_comment": "元数据键应被跳过",
        "upload": ["上传", "upload", "文件上传", "图片上传", "附件"],
        "bypass": ["绕过", "bypass", "规避"],
        "webshell": ["webshell", "getshell", "一句话"]
    }"#;

    fn syn() -> Synonyms {
        Synonyms::from_json_str(SAMPLE)
    }

    #[test]
    fn metadata_keys_are_skipped() {
        let s = syn();
        assert!(!s.concept_forms.contains_key("_comment"));
        assert!(s.concept_forms.contains_key("upload"));
    }

    #[test]
    fn merges_synonym_surface_forms_into_one_group() {
        // 文件/上传/图片上传 都归到 upload，最终只占一个组位
        let groups = build_groups("文件上传绕过", &syn());
        let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, vec!["upload", "bypass"], "同义词必须合并成一组");

        let upload = &groups[0];
        // 写法分词后应包含「图片 上传」与「上传」两种
        assert!(
            upload.phrases.iter().any(|p| p == "图片 上传"),
            "{:?}",
            upload.phrases
        );
        assert!(
            upload.phrases.iter().any(|p| p == "upload"),
            "{:?}",
            upload.phrases
        );
    }

    #[test]
    fn getshell_lands_in_webshell_concept() {
        // 这是 P0-2 的核心用例：900080 标题写 webshell，查询写 getshell
        let groups = build_groups("getshell", &syn());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "webshell");
        assert!(groups[0].phrases.iter().any(|p| p == "webshell"));
    }

    #[test]
    fn unknown_terms_become_their_own_group() {
        // jieba 把「区块链」切成 区块|链，两者都不在词表里 → 各成一组，原样作为写法。
        // （文档 P0-2 负样本 `拜占庭容错 区块链共识` 依赖这个行为：链是高频词，
        // 自成一组后只顶一个组位，过不了 minimum_should_match。）
        let groups = build_groups("区块链", &syn());
        let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, vec!["区块", "链"]);
        assert_eq!(groups[0].phrases, vec!["区块".to_string()]);
        assert_eq!(groups[1].phrases, vec!["链".to_string()]);
    }

    #[test]
    fn empty_synonyms_degrades_to_per_term_groups() {
        let groups = build_groups("图片上传", &Synonyms::default());
        let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, vec!["图片", "上传"]);
    }

    #[test]
    fn single_char_forms_do_not_over_merge() {
        // 表里有单字写法时不该靠「包含关系」把无关词元吞进来
        let s = Synonyms::from_json_str(r#"{"chain": ["链"]}"#);
        let groups = build_groups("链路", &s);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "链路", "单字写法不允许做包含匹配");
    }

    #[test]
    fn dedupes_repeated_terms() {
        let groups = build_groups("上传 上传 绕过", &syn());
        assert_eq!(groups.len(), 2, "重复词元只算一组");
    }

    #[test]
    fn match_expr_is_quoted_or() {
        let g = Group {
            name: "x".into(),
            phrases: vec!["a".into(), "b c".into()],
        };
        assert_eq!(expr_of(&g), "\"a\" OR \"b c\"");
    }
}
