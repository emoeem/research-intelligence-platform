//! `rtis-curate`：curation/*.py 的 Rust 入口。
//!
//! ```text
//! rtis-curate import-skills [--dry-run] [--only 子串] [--out 记录.json]
//! rtis-curate link-skills   [--dry]
//! rtis-curate validate-overlay
//! rtis-curate search-overlay [--evidence-level K2] [--lifecycle ...] [--category ...]
//!                             [--dedup-status ...] [--missing-evidence] [--relation-poc ...]
//! ```
//!
//! 退出码与 Python 版一致：import-skills 有失败条 → 1；link-skills 有条跳过 → 1；
//! validate-overlay 不过 → 1（同时把 `FAIL: ...` 写到 stderr）。

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match rtis_kit::curation::dispatch(&args) {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("rtis-curate: {e}");
            std::process::exit(2);
        }
    }
}
