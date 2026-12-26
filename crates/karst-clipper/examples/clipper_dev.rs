//! M6a 手工验证用独立剪藏服务（内存 MockSink + tracing 日志）。
//!
//! 运行：
//! `cargo run --offline -p karst-clipper --example clipper_dev -- --token test-token`
//! 然后用 curl 访问 `/ping`、`/notes` 等端点；Ctrl-C 退出。

use std::sync::Arc;

use karst_clipper::{ClipperConfig, ClipperServer, MockSink};
use tracing_subscriber::EnvFilter;

fn arg_value(args: &[String], name: &str) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == name {
            return iter.next().cloned();
        }
        if let Some(value) = arg.strip_prefix(&format!("{name}=")) {
            return Some(value.to_owned());
        }
    }
    None
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let token = arg_value(&args, "--token").unwrap_or_else(|| "test-token".to_owned());
    let port = arg_value(&args, "--port")
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(karst_clipper::DEFAULT_PORT);
    let level = arg_value(&args, "--log-level");
    let filter = match level.as_deref() {
        Some(level) => EnvFilter::new(level),
        None => EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
    };
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();

    let sink = Arc::new(MockSink::new());
    let config = ClipperConfig {
        port,
        token,
        enabled: true,
    };
    let handle = match ClipperServer::start(config, sink).await {
        Ok(handle) => handle,
        Err(err) => {
            eprintln!("clipper_dev: 启动失败：{err}");
            std::process::exit(1);
        }
    };
    println!("clipper_dev listening on 127.0.0.1:{}", handle.port);
    std::future::pending::<()>().await;
    #[allow(unreachable_code)]
    handle.shutdown().await;
}
