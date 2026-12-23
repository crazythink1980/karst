//! frontmatter 与正文的拆分。

use karst_core::{Frontmatter, KarstError, yaml_bridge};

/// 拆出 frontmatter 与正文。返回 `(Frontmatter, 正文切片)`。
pub fn split_frontmatter(md: &str) -> Result<(Frontmatter, &str), KarstError> {
    let Some(after_open) = md
        .strip_prefix("---\n")
        .or_else(|| md.strip_prefix("---\r\n"))
    else {
        return Err(KarstError::Frontmatter {
            reason: "缺少 frontmatter（文件必须以 --- 行开头）".to_owned(),
        });
    };

    // 找到下一行恰好为 "---" 的位置（字节偏移）
    let mut offset = 0usize;
    let mut close: Option<(usize, usize)> = None; // (yaml 结束偏移, 正文开始偏移)
    for line in after_open.split_inclusive('\n') {
        let line_start = offset;
        offset += line.len();
        let trimmed = line.trim_end_matches('\n').trim_end_matches('\r');
        if trimmed == "---" {
            close = Some((line_start, offset));
            break;
        }
    }

    let Some((yaml_end, body_start)) = close else {
        return Err(KarstError::Frontmatter {
            reason: "frontmatter 缺少结束分隔线 ---".to_owned(),
        });
    };
    let yaml_text = &after_open[..yaml_end];
    let body = &after_open[body_start..];
    let fm = yaml_bridge::from_str(yaml_text)?;
    Ok((fm, body))
}
