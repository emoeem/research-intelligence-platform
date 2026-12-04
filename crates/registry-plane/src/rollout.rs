//! 灰度分流决策（方案 §7.2 分流契约，纯函数，可单测）。
//!
//! 语义（进契约，可被契约测试校验）：
//!
//! ```text
//! 选中 ⇔ sha2(entry_id || caller_id) 前 4 字节转 u32 mod 100 < rollout_percent
//! ```
//!
//! 用 `sha2` 而不引新哈希依赖；决策是纯函数，本卡只保证「语义有定义、
//! 状态有存储、决策函数有单测」，真正的流量切分点在 F5 的 mcp-server /
//! tool-engine 派发面上（§9 备选 D：本卡不实现执行器）。

/// 分流是否选中。
///
/// - `percent == 0` 恒 false（未放量）；
/// - `percent >= 100` 恒 true（全量）；
/// - 其余按 `sha2(entry_id || caller_id)` 前 4 字节取 u32 后 `mod 100`，
///   与 `percent` 比大小。
///
/// 同一 `(entry_id, caller_id)` 恒定命中同一侧（分流稳定性），不同
/// `caller_id` 之间近似均匀（`mod 100` 的偏置 < 1/2^32，可忽略）。
pub fn select(entry_id: &str, caller_id: &str, percent: i64) -> bool {
    if percent <= 0 {
        return false;
    }
    if percent >= 100 {
        return true;
    }
    let bucket = bucket_of(entry_id, caller_id);
    bucket < percent
}

/// `sha2(entry_id || caller_id)` 前 4 字节转 u32 后 `mod 100`。
///
/// 大端序取前 4 字节（与「前 4 字节转 u32」的字面语义一致；小端只是换一种
/// 同样均匀的映射，不影响分流统计性质）。
pub fn bucket_of(entry_id: &str, caller_id: &str) -> i64 {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(entry_id.as_bytes());
    h.update(caller_id.as_bytes());
    let digest = h.finalize();
    let n = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
    i64::from(n % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_never_selected() {
        for i in 0..50 {
            assert!(!select("tool:x@1.0.0", &format!("caller-{i}"), 0));
        }
    }

    #[test]
    fn hundred_always_selected() {
        for i in 0..50 {
            assert!(select("tool:x@1.0.0", &format!("caller-{i}"), 100));
        }
    }

    #[test]
    fn negative_treated_as_off() {
        assert!(!select("tool:x@1.0.0", "c", -1));
    }

    #[test]
    fn stable_for_same_pair() {
        let a = select("entry:a@1.0.0", "caller-1", 50);
        let b = select("entry:a@1.0.0", "caller-1", 50);
        assert_eq!(a, b);
    }

    #[test]
    fn monotone_in_percent() {
        // 同一对 (entry, caller)：percent 越大越不可能从「选中」翻回「不选中」。
        for i in 0..200 {
            let caller = format!("caller-{i}");
            let mut last = false;
            for p in 0..=100 {
                let now = select("entry:m@1.0.0", &caller, p);
                if last {
                    assert!(now, "percent {p} 回退：选中后又不选中");
                }
                last = now;
            }
        }
    }

    #[test]
    fn roughly_uniform_distribution() {
        // 10k 个 caller 在 50% 下应落在 [4000, 6000]（宽松界，避免 flaky）。
        let hits = (0..10_000)
            .filter(|i| select("entry:d@1.0.0", &format!("c{i}"), 50))
            .count();
        assert!(
            (4000..=6000).contains(&hits),
            "50% 分流命中 {hits}/10000，分布异常"
        );
    }

    #[test]
    fn bucket_in_range() {
        for i in 0..1000 {
            let b = bucket_of("e@1.0.0", &format!("c{i}"));
            assert!((0..100).contains(&b), "bucket {b} 越界");
        }
    }

    #[test]
    fn different_entries_differ() {
        // 不同 entry 的同一 caller 不应全同桶（否则 entry_id 没参与哈希）。
        let same = (0..50)
            .filter(|i| {
                bucket_of("a@1.0.0", &format!("c{i}")) == bucket_of("b@1.0.0", &format!("c{i}"))
            })
            .count();
        assert!(same < 50, "entry_id 未参与哈希（全部同桶）");
    }
}
