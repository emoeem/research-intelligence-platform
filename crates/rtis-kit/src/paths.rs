//! 路径解析：kit 根目录与各子目录。
//!
//! 与 `rt.py` 的解析顺序一致：
//! `RT_HOME` → `REDTEAM_HOME` → kit 自身目录（2026-11-09 解耦后默认就是
//! `<repo>/integrations/rtis`）。
//!
//! 编译成二进制后「自身目录」不再是脚本目录，所以这里多一层：
//! 从可执行文件所在目录向上找 `knowledge.db` 或 `rtis.py`，找到即认为是 kit 根；
//! 再退回编译期记录的 `CARGO_MANIFEST_DIR/../../integrations/rtis`。

use std::path::{Path, PathBuf};

/// kit 根目录（含 `knowledge.db` / `pocs/` / `skills/`）。
pub fn kit_home() -> PathBuf {
    if let Some(v) = env_path("RT_HOME") {
        return v;
    }
    if let Some(v) = env_path("REDTEAM_HOME") {
        return v;
    }
    if let Some(v) = exe_relative_home() {
        return v;
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../integrations/rtis")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("integrations/rtis"))
}

/// 知识库路径（可用 `RT_KB` 覆盖，测试用）。
pub fn kb_path() -> PathBuf {
    env_path("RT_KB").unwrap_or_else(|| kit_home().join("knowledge.db"))
}

/// POC 落盘目录。
pub fn pocs_dir() -> PathBuf {
    kit_home().join("pocs")
}

/// skill 目录（125 个 .md 的扁平目录）。
pub fn skills_dir() -> PathBuf {
    kit_home().join("skills")
}

/// engagement 目录。
pub fn engagements_dir() -> PathBuf {
    kit_home().join("engagements")
}

/// 当前 engagement 名（`current` 文件内容）。
pub fn current_engagement() -> Option<String> {
    let p = kit_home().join("current");
    let raw = std::fs::read_to_string(p).ok()?;
    let v = raw.trim().to_string();
    if v.is_empty() {
        None
    } else {
        Some(v)
    }
}

fn env_path(key: &str) -> Option<PathBuf> {
    let raw = std::env::var(key).ok()?;
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    Some(expand_home(t))
}

/// 展开 `~/` 前缀（Python 侧用 `os.path.expanduser`）。
pub fn expand_home(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return Path::new(&home).join(rest);
        }
    }
    if raw == "~" {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home);
        }
    }
    PathBuf::from(raw)
}

fn exe_relative_home() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let mut dir = exe.parent()?;
    for _ in 0..8 {
        // 判据必须足够特异：只认 `pocs/` 会被仓库外同名目录误命中
        // （实测 `/media/emo/code/pensting/pocs` 就是个无关目录，导致
        // `kit_home()` 指向 `/media/emo/code/pensting`，知识库直接"不存在"）。
        let looks_like_kit = dir.join("knowledge.db").is_file()
            || (dir.join("pocs").is_dir() && dir.join("skills").is_dir());
        if looks_like_kit {
            return Some(dir.to_path_buf());
        }
        dir = dir.parent()?;
    }
    None
}

/// 仓库根（向上找含 `[workspace]` 的 `Cargo.toml`）。
pub fn repo_root() -> Option<PathBuf> {
    let mut dir = std::env::current_dir().ok()?;
    loop {
        let cargo = dir.join("Cargo.toml");
        if let Ok(text) = std::fs::read_to_string(&cargo) {
            if text.contains("[workspace]") {
                return Some(dir);
            }
        }
        dir = dir.parent()?.to_path_buf();
    }
}

/// Python 解释器路径（仅用于仍需调用 legacy `eri_p2.py` 的场合）。
pub fn python_bin() -> String {
    std::env::var("RT_PYTHON")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "python3".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, OnceLock};

    /// 本模块的多个用例都会读/写 `RT_HOME`、`RT_PYTHON` 等进程级环境变量。
    /// `cargo test` 默认多线程跑同一二进制里的用例，环境变量是**进程全局**的，
    /// 于是 `kit_home_prefers_rt_home` set_var 的 `/tmp/kit-probe` 会被
    /// `kit_home_points_at_a_real_kit_directory` 读到，后者断言「像真的 kit 根」
    /// 就必然炸——这是实测过的**并发抖动**（单线程 61 passed，默认并发偶发 1 failed）。
    /// 凡是碰环境变量的用例都必须先拿这把锁，不能用 `--test-threads=1` 兜。
    fn env_guard() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn kit_home_points_at_a_real_kit_directory() {
        let _g = env_guard();
        // 显式清掉外部注入的 RT_HOME/REDTEAM_HOME：本用例验的是「没有 env 时的兜底解析」，
        // 环境里若真有这两个变量（开发机常态），测的就不是同一件事了。
        let old_rt = std::env::var("RT_HOME").ok();
        let old_redteam = std::env::var("REDTEAM_HOME").ok();
        unsafe {
            std::env::remove_var("RT_HOME");
            std::env::remove_var("REDTEAM_HOME");
        }
        let home = kit_home();
        assert!(
            home.join("skills").is_dir(),
            "kit_home()={} 不像 kit 根（缺 skills/）—— 检查 exe_relative_home 是否被同名 pocs/ 误命中",
            home.display()
        );
        assert!(home.join("knowledge.db").is_file() || home.join("pocs").is_dir());
        match old_rt {
            Some(v) => unsafe { std::env::set_var("RT_HOME", v) },
            None => unsafe { std::env::remove_var("RT_HOME") },
        }
        match old_redteam {
            Some(v) => unsafe { std::env::set_var("REDTEAM_HOME", v) },
            None => unsafe { std::env::remove_var("REDTEAM_HOME") },
        }
    }

    #[test]
    fn expand_home_handles_tilde() {
        let _g = env_guard();
        let old_home = std::env::var("HOME").ok();
        unsafe {
            std::env::set_var("HOME", "/tmp/fake-home");
        }
        assert_eq!(expand_home("~/x/y"), PathBuf::from("/tmp/fake-home/x/y"));
        assert_eq!(expand_home("~"), PathBuf::from("/tmp/fake-home"));
        assert_eq!(expand_home("/abs/path"), PathBuf::from("/abs/path"));
        assert_eq!(expand_home("rel"), PathBuf::from("rel"));
        match old_home {
            Some(v) => unsafe { std::env::set_var("HOME", v) },
            None => unsafe { std::env::remove_var("HOME") },
        }
    }

    #[test]
    fn kit_home_prefers_rt_home() {
        let _g = env_guard();
        let old = std::env::var("RT_HOME").ok();
        unsafe {
            std::env::set_var("RT_HOME", "/tmp/kit-probe");
        }
        assert_eq!(kit_home(), PathBuf::from("/tmp/kit-probe"));
        match old {
            Some(v) => unsafe { std::env::set_var("RT_HOME", v) },
            None => unsafe { std::env::remove_var("RT_HOME") },
        }
    }

    #[test]
    fn python_bin_defaults_to_python3() {
        let _g = env_guard();
        let old = std::env::var("RT_PYTHON").ok();
        unsafe {
            std::env::remove_var("RT_PYTHON");
        }
        assert_eq!(python_bin(), "python3");
        match old {
            Some(v) => unsafe { std::env::set_var("RT_PYTHON", v) },
            None => unsafe { std::env::remove_var("RT_PYTHON") },
        }
    }
}
