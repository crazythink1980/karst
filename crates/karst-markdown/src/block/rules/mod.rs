//! 块级解析规则辅助：一种块类型一个模块，事件循环只负责调度。
//!
//! 新增块类型时优先在对应规则模块中补充解析/收尾逻辑，再接入 `block::parser`。

pub(crate) mod code_block;
pub(crate) mod divider;
pub(crate) mod footnote;
pub(crate) mod heading;
pub(crate) mod html;
pub(crate) mod image;
pub(crate) mod link_ref;
pub(crate) mod list;
pub(crate) mod math;
pub(crate) mod paragraph;
pub(crate) mod quote;
pub(crate) mod table;
