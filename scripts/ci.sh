#!/usr/bin/env bash
# Karst 本地质量门禁：格式、clippy（warnings as errors）、全工作区测试。
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --all -- --check
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo test --offline --workspace
./scripts/check-docs.sh
