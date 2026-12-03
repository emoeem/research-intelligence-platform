//! 分词：中文交给 jieba-rs，ASCII 标识符按显式规则保留。
//!
//! **为什么中文不自己数 n-gram**：早期实现（`integrations/rtis/build_lexicon.mjs` +
//! `rtis-bridge.js` 的 `segmentCjk`）靠统计文档频率 + 寄生率来判「哪些 bigram 是词内
//! 碎片」，本质是在重新发明中文分词。jieba-rs 是成熟实现（词典压缩内嵌，无运行时
//! 外部依赖），实测把同一批真实查询切得比自造词表更准：
//!
//! ```text
//! 文件上传绕过          → 文件 | 上传 | 绕过   （自造 2-gram 产出 6 个，含"件上""传绕"两个伪词）
//! 业务逻辑漏洞          → 业务 | 逻辑 | 漏洞
//! 错误响应当价格预言机    → 错误 | 响应 | 当 | 价格 | 预言 | 机
//! ```
//!
//! jieba 的误差是「多切一刀」（`重编码`→`重`+`编码`），而非「切出语料里不存在的伪词」。
//! 前者只让某个词元少一次命中，后者会凭空拉高覆盖率分母——实测后者才是把召回压垮的那类。
//!
//! **为什么 ASCII 不走 jieba**：jieba 会在 `-` `_` `.` 上断开（`CVE-2024-1234` →
//! `CVE`|`2024`|`1234`，`_tpl_upload` → `tpl`|`upload`），而知识库里这些是**精确标识符**
//! （CVE 编号、模板标记、nginx 变量名）。所以 ASCII 段用显式规则处理，并且**整串与
//! 分段都入索引**：整串 IDF 高、适合精确定位；分段保证「只记得关键字」时仍能命中。
//! 词频虚高由 bm25 的 IDF 自动稀释，不需要在这里做取舍。
//!
//! 纪律：索引侧与查询侧必须走**同一个**函数，否则 FTS5 的词元对不上。

use jieba_rs::Jieba;
use std::sync::OnceLock;

/// 进程级单例：jieba 词典初始化约 60~90ms，不值得每次查询重建。
fn jieba() -> &'static Jieba {
    static INSTANCE: OnceLock<Jieba> = OnceLock::new();
    INSTANCE.get_or_init(Jieba::new)
}

/// 分词并拼成 FTS5 可消费的空格分隔串。
///
/// 处理要点：
/// - 中文段交给 jieba（含单字，`泛微`→`泛`+`微` 时单字仍保留，否则专有名词彻底失联）；
/// - ASCII 段按 [`ascii_tokens`] 处理，保留 `-` `_` `.` `+` 组成的标识符；
/// - 全部小写化（FTS5 unicode61 自身不分大小写，但两侧必须同形）；
/// - 纯标点词元丢弃。
pub fn segment(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut out: Vec<String> = Vec::new();
    let mut ascii_run = String::new();

    let flush_ascii = |run: &mut String, out: &mut Vec<String>| {
        if !run.is_empty() {
            out.extend(ascii_tokens(run));
            run.clear();
        }
    };

    // 先把文本切成「ASCII 标识符段」与「其余（中文/标点）段」，其余段才进 jieba。
    let mut rest = String::new();
    let flush_rest = |rest: &mut String, out: &mut Vec<String>| {
        if rest.is_empty() {
            return;
        }
        for raw in jieba().cut(rest, false) {
            push_clean(raw, out);
        }
        rest.clear();
    };

    for ch in text.chars() {
        if is_ascii_ident_char(ch) {
            flush_rest(&mut rest, &mut out);
            ascii_run.push(ch);
        } else {
            flush_ascii(&mut ascii_run, &mut out);
            rest.push(ch);
        }
    }
    flush_ascii(&mut ascii_run, &mut out);
    flush_rest(&mut rest, &mut out);

    out.join(" ")
}

/// 查询侧：分词后去重，保持首次出现顺序。
///
/// 去重是必要的：jieba 对重复输入重复输出，而 FTS5 的 `"x" OR "x"` 只是白做功。
pub fn query_terms(query: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut terms = Vec::new();
    for tok in segment(query).split_whitespace() {
        if seen.insert(tok.to_string()) {
            terms.push(tok.to_string());
        }
    }
    terms
}

/// ASCII 标识符字符集：字母、数字、下划线、点、连字符、加号、斜杠。
///
/// 斜杠不在内——`a/b` 在中文语境里通常是并列关系（`上传/下载`），不该当成一个标识符。
fn is_ascii_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-' | '+')
}

/// 把一段 ASCII 标识符展开成词元：整串 + 按 `-` `_` `.` `+` 拆出的分段。
///
/// 分段只保留长度 ≥2 的片段，单字符片段（`x-amz` 的 `x`）信息量太低，
/// 留在索引里只会给 IDF 添噪声。
fn ascii_tokens(run: &str) -> Vec<String> {
    let lower = run.to_lowercase();
    // 纯标点段（`-`、`--`、`...`）没有信息量：`上传 - 绕过` 里的 `-` 不该进索引。
    // 判据是「至少含一个字母或数字」，而不是「长度 ≥2」——`--` 长度够但没有语义。
    if !lower.chars().any(|c| c.is_alphanumeric()) {
        return Vec::new();
    }
    let mut out = Vec::new();
    // 整串：含标识符标点（精确标识符）或多字符（普通词）时保留
    if lower.chars().any(|c| matches!(c, '_' | '.' | '-' | '+')) || lower.chars().count() >= 2 {
        out.push(lower.clone());
    }
    for part in lower.split(['-', '_', '.', '+']) {
        if part.chars().count() >= 2 && part != lower {
            out.push(part.to_string());
        }
    }
    out
}

/// 清洗 jieba 产出的单个词元并推入结果：去空白、丢纯标点、小写化。
fn push_clean(raw: &str, out: &mut Vec<String>) {
    let word = raw.trim();
    if word.is_empty() {
        return;
    }
    // 纯标点/空白词元直接丢弃（`-` `/` `(` 之类）
    if !word.chars().any(|c| c.is_alphanumeric() || is_han(c)) {
        return;
    }
    out.push(word.to_lowercase());
}

/// Han 字符判定（CJK 统一表意文字 + 扩展 A + 兼容区）。
pub fn is_han(c: char) -> bool {
    matches!(c,
        '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '\u{F900}'..='\u{FAFF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_real_queries_into_words_not_bigrams() {
        // 这四条是 bench_search.mjs 里真实用过的查询；断言的是「jieba 切出的是词」，
        // 而不是早期 2-gram 实现会产出的伪词（件上/传绕/片上）。
        assert_eq!(segment("文件上传绕过"), "文件 上传 绕过");
        assert_eq!(segment("图片上传"), "图片 上传");
        assert_eq!(segment("业务逻辑漏洞"), "业务 逻辑 漏洞");
    }

    #[test]
    fn keeps_ascii_identifiers_whole_and_split() {
        let t = segment("CVE-2024-1234");
        // 整串保留（精确 CVE 检索依赖它）
        assert!(t.contains("cve-2024-1234"), "{t}");
        // 分段也在（只记得数字时仍能命中）
        assert!(
            t.contains("cve") && t.contains("2024") && t.contains("1234"),
            "{t}"
        );

        let t2 = segment("_tpl_upload");
        assert!(t2.contains("_tpl_upload"), "{t2}");
        assert!(t2.contains("upload"), "{t2}");

        let t3 = segment("x-amz-cf-pop");
        assert!(t3.contains("x-amz-cf-pop"), "{t3}");
        // 单字符分段（x）不入索引
        assert!(!t3.split_whitespace().any(|w| w == "x"), "{t3}");
    }

    #[test]
    fn drops_punctuation_only_tokens() {
        let s = segment("上传 - 绕过 / webshell");
        assert!(!s.split_whitespace().any(|t| t == "-" || t == "/"));
        assert!(s.contains("上传") && s.contains("绕过") && s.contains("webshell"));
    }

    #[test]
    fn query_terms_are_deduped_and_ordered() {
        let terms = query_terms("上传 上传 webshell 绕过");
        assert_eq!(terms, vec!["上传", "webshell", "绕过"]);
    }

    #[test]
    fn empty_input_is_empty_output() {
        assert_eq!(segment(""), "");
        assert!(query_terms("").is_empty());
        assert!(query_terms("   ").is_empty());
    }

    #[test]
    fn index_and_query_segmentation_are_symmetric() {
        // 对称性是 FTS5 正确性的前提：索引串里的每个词元，查询串必须能产出同形词元。
        for q in [
            "图片上传点能否落 webshell",
            "CVE-2021-44228 Log4j",
            "签名 URL 不绑定身份",
            "Telegram initData 校验",
        ] {
            let idx = segment(q);
            let qry = query_terms(q);
            for term in &qry {
                assert!(
                    idx.contains(term.as_str()),
                    "asymmetry for {term:?} in {q:?}"
                );
            }
        }
    }

    #[test]
    fn han_detection_covers_extended_blocks() {
        assert!(is_han('中'));
        assert!(is_han('\u{3400}')); // 扩展 A 首字
        assert!(!is_han('a'));
        assert!(!is_han('1'));
    }
}
