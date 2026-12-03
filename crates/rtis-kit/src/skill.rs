//! skill 库（原 `rt.py` 的 skill 面）。
//!
//! 125 个 `<name>.md`，YAML front-matter 带 `name / description / whenToUse / role / enabled`。
//! 只读：目录不存在时返回空列表，不报错。

use serde_json::{json, Map, Value};
use std::path::Path;

use crate::paths;

/// 解析 YAML front-matter。
///
/// 只认「首行 `---` 到下一行 `---`」之间的 `key: value`，且跳过缩进行（多行值）。
/// 值两端成对的引号会被剥掉 —— 原实现如此，保持字形不变。
pub fn parse_front_matter(text: &str) -> (Map<String, Value>, String) {
    let mut meta = Map::new();
    let mut body = text.to_string();
    if text.starts_with("---") {
        let lines: Vec<&str> = text.split('\n').collect();
        let mut end = None;
        for (i, line) in lines.iter().enumerate().skip(1) {
            if line.trim() == "---" {
                end = Some(i);
                break;
            }
        }
        if let Some(end) = end {
            for line in &lines[1..end] {
                let first = line.chars().next();
                if matches!(first, Some(' ') | Some('\t') | None) || !line.contains(':') {
                    continue;
                }
                let (k, v) = line.split_once(':').unwrap_or((line, ""));
                let mut v = v.trim().to_string();
                let chars: Vec<char> = v.chars().collect();
                if chars.len() >= 2 {
                    let (a, b) = (chars[0], chars[chars.len() - 1]);
                    if a == b && (a == '"' || a == '\'') {
                        v = chars[1..chars.len() - 1].iter().collect();
                    }
                }
                meta.insert(k.trim().to_string(), json!(v));
            }
            body = lines[end + 1..].join("\n");
            body = body.trim_start_matches('\n').to_string();
        }
    }
    (meta, body)
}

fn s(meta: &Map<String, Value>, key: &str) -> String {
    meta.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn enabled_of(meta: &Map<String, Value>) -> bool {
    let raw = meta
        .get("enabled")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "true".to_string());
    raw.trim().to_lowercase() != "false"
}

fn md_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().map(|x| x == "md").unwrap_or(false))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// 列出 skill（可按 role 过滤）。
pub fn list_skills(role: Option<&str>) -> Vec<Value> {
    let mut out = Vec::new();
    let dir = paths::skills_dir();
    if !dir.is_dir() {
        return out;
    }
    for f in md_files(&dir) {
        let text = match std::fs::read(&f) {
            Ok(b) => String::from_utf8_lossy(&b).to_string(),
            Err(e) => {
                eprintln!(
                    "[skill] 读不了 {}: {e}",
                    f.file_name().unwrap_or_default().to_string_lossy()
                );
                continue;
            }
        };
        let (meta, _) = parse_front_matter(&text);
        let stem = f
            .file_stem()
            .map(|x| x.to_string_lossy().to_string())
            .unwrap_or_default();
        let name = {
            let n = s(&meta, "name");
            if n.is_empty() {
                stem.clone()
            } else {
                n
            }
        };
        let item_role = s(&meta, "role");
        if let Some(want) = role {
            let want = want.trim().to_lowercase();
            if !want.is_empty() && item_role.to_lowercase() != want {
                continue;
            }
        }
        out.push(json!({
            "name": name,
            "role": item_role,
            "description": s(&meta, "description"),
            "whenToUse": s(&meta, "whenToUse"),
            "enabled": enabled_of(&meta),
            "file": f.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default(),
            "path": f.to_string_lossy(),
            "bytes": std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0),
        }));
    }
    out.sort_by(|a, b| {
        let ka = (
            a.get("role")
                .and_then(|v| v.as_str())
                .filter(|x| !x.is_empty())
                .unwrap_or("zzz")
                .to_string(),
            a.get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        );
        let kb = (
            b.get("role")
                .and_then(|v| v.as_str())
                .filter(|x| !x.is_empty())
                .unwrap_or("zzz")
                .to_string(),
            b.get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        );
        ka.cmp(&kb)
    });
    out
}

/// 取单个 skill 正文。名字大小写不敏感，`.md` 后缀可有可无。
pub fn get_skill(name: &str) -> Option<Value> {
    let mut name = name.trim().to_string();
    if name.ends_with(".md") {
        name.truncate(name.len() - 3);
    }
    let dir = paths::skills_dir();
    let mut f = dir.join(format!("{name}.md"));
    if !f.exists() {
        let want = name.to_lowercase();
        let cand = md_files(&dir).into_iter().find(|p| {
            p.file_stem()
                .map(|s| s.to_string_lossy().to_lowercase() == want)
                .unwrap_or(false)
        });
        f = cand?;
    }
    let text = std::fs::read(&f)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).to_string())?;
    let (meta, body) = parse_front_matter(&text);
    let stem = f
        .file_stem()
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_default();
    let n = s(&meta, "name");
    Some(json!({
        "name": if n.is_empty() { stem } else { n },
        "role": s(&meta, "role"),
        "description": s(&meta, "description"),
        "whenToUse": s(&meta, "whenToUse"),
        "enabled": enabled_of(&meta),
        "path": f.to_string_lossy(),
        "bytes": std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0),
        "body": body,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_front_matter_and_body() {
        let text =
            "---\nname: hunt-ssrf\ndescription: \"SSRF 探测\"\nrole: vuln-scan\n---\n\n# 正文\n";
        let (meta, body) = parse_front_matter(text);
        assert_eq!(meta.get("name").unwrap(), "hunt-ssrf");
        assert_eq!(meta.get("description").unwrap(), "SSRF 探测");
        assert_eq!(meta.get("role").unwrap(), "vuln-scan");
        assert_eq!(body, "# 正文\n");
    }

    #[test]
    fn skips_indented_and_colonless_lines() {
        let text = "---\nname: x\n  nested: y\nnovalue\nrole: recon\n---\nbody";
        let (meta, body) = parse_front_matter(text);
        assert_eq!(meta.len(), 2);
        assert!(!meta.contains_key("nested"));
        assert_eq!(body, "body");
    }

    #[test]
    fn no_front_matter_keeps_whole_text() {
        let text = "# just markdown\n";
        let (meta, body) = parse_front_matter(text);
        assert!(meta.is_empty());
        assert_eq!(body, text);
    }

    #[test]
    fn unterminated_front_matter_is_kept_as_body() {
        let text = "---\nname: x\n# no closing fence\n";
        let (meta, body) = parse_front_matter(text);
        assert!(meta.is_empty());
        assert_eq!(body, text);
    }

    #[test]
    fn enabled_defaults_true_and_false_is_honored() {
        let mut m = Map::new();
        assert!(enabled_of(&m));
        m.insert("enabled".into(), json!("False"));
        assert!(!enabled_of(&m));
        m.insert("enabled".into(), json!("off"));
        assert!(enabled_of(&m));
    }

    #[test]
    fn get_skill_returns_none_for_unknown_name() {
        assert!(get_skill("zzz-no-such-skill").is_none());
    }
}
