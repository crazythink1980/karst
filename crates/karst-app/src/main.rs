//! Karst 二进制入口：逻辑在 `karst_app::run`，这里只负责错误输出与退出码。

fn main() {
    if let Err(e) = karst_app::run() {
        eprintln!("karst-app: {e}");
        std::process::exit(1);
    }
}
