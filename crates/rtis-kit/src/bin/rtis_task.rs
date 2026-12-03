//! `rtis-task`：RTIS 编排层 CLI（任务状态机 / 站型画像 / 知识门禁 / 工作流路由 /
//! 交接协议 / 技能推荐 / 工具注册表 / 复盘 / 离线回归）。
//!
//! 这是 `integrations/rtis/rtis.py` 的 Rust 实现。参数解析与输出形状逐字段对齐原实现，
//! 因此可以被 `rtis.py` 的既有调用方（脚本、MCP 桥、CI）直接替换。

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match rtis_kit::task::dispatch(&argv) {
        Ok(code) => std::process::exit(code),
        Err(msg) => {
            // argparse 的参数错误走 stderr + exit 2，这里保持一致：
            // 脚本靠退出码判参数错，靠 stdout 判业务结果，两者不能混。
            eprintln!("rtis-task: error: {msg}");
            std::process::exit(2);
        }
    }
}
