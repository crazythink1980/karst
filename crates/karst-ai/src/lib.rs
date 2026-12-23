//! `karst-ai`：本地优先 AI 与确认层。
//!
//! 职责（DESIGN.md §4.2）：`AiProposal` 确认层类型与流程、检索查询构造、
//! 模型适配（ONNX embedding / Candle / Ollama / 远程 opt-in）、降级。
//!
//! 没有任何绕过 `Command` 的写权限（不依赖 `karst-vault`）。
//! 只允许依赖 `karst-core`。当前状态：M0 空壳（仅 crate 文档注释，无实现）。
