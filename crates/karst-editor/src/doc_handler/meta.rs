//! frontmatter 元数据命令。

use karst_core::{
    Command, CommandEffect, KarstError, format_rfc3339, parse_rfc3339_utc, serde_json,
};

use super::DocHandler;

/// `SetMeta` 的 `key` 字节长度上限
pub(crate) const MAX_META_KEY_BYTES: usize = 4096;

impl DocHandler {
    pub(crate) fn cmd_set_meta(
        &mut self,
        key: &str,
        value: &serde_json::Value,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        if key == "id" || key == "updated" {
            return Err(KarstError::InvalidCommand {
                reason: format!("SetMeta 不允许修改受保护字段 {key:?}"),
            });
        }
        if key.is_empty() {
            return Err(KarstError::InvalidCommand {
                reason: "SetMeta 的 key 不能为空".to_owned(),
            });
        }
        if key.len() > MAX_META_KEY_BYTES {
            return Err(KarstError::InvalidCommand {
                reason: format!("SetMeta 的 key 超过 {MAX_META_KEY_BYTES} 字节上限"),
            });
        }

        let old_json: serde_json::Value = match key {
            "title" => {
                let Some(new_title) = value.as_str() else {
                    return Err(KarstError::InvalidCommand {
                        reason: "title 必须是字符串".to_owned(),
                    });
                };
                let old = std::mem::replace(&mut self.document.meta.title, new_title.to_owned());
                serde_json::Value::String(old)
            }
            "tags" => {
                let Some(items) = value.as_array() else {
                    return Err(KarstError::InvalidCommand {
                        reason: "tags 必须是字符串数组".to_owned(),
                    });
                };
                let mut new_tags = Vec::with_capacity(items.len());
                for item in items {
                    let Some(s) = item.as_str() else {
                        return Err(KarstError::InvalidCommand {
                            reason: "tags 的每个元素都必须是字符串".to_owned(),
                        });
                    };
                    new_tags.push(s.to_owned());
                }
                let old = std::mem::replace(&mut self.document.meta.tags, new_tags);
                serde_json::Value::Array(old.into_iter().map(serde_json::Value::String).collect())
            }
            "source_url" => {
                let new_url = match value {
                    serde_json::Value::Null => None,
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => {
                        return Err(KarstError::InvalidCommand {
                            reason: "source_url 必须是字符串或 null".to_owned(),
                        });
                    }
                };
                let old = std::mem::replace(&mut self.document.meta.source_url, new_url);
                match old {
                    Some(s) => serde_json::Value::String(s),
                    None => serde_json::Value::Null,
                }
            }
            "created" => {
                let Some(s) = value.as_str() else {
                    return Err(KarstError::InvalidCommand {
                        reason: "created 必须是 RFC 3339 字符串".to_owned(),
                    });
                };
                let Some(parsed) = parse_rfc3339_utc(s) else {
                    return Err(KarstError::InvalidCommand {
                        reason: format!("created 不是合法的 RFC 3339 时间：{s:?}"),
                    });
                };
                let old = std::mem::replace(&mut self.document.meta.created, parsed);
                serde_json::Value::String(format_rfc3339(&old))
            }
            // 其余 key 进入 extra；值为 null 表示删除该字段（不存在时无副作用）
            _ => {
                let old = if value.is_null() {
                    self.document.meta.extra.remove(key)
                } else {
                    self.document
                        .meta
                        .extra
                        .insert(key.to_owned(), value.clone())
                };
                old.unwrap_or(serde_json::Value::Null)
            }
        };

        let effect = CommandEffect {
            content_changed: true,
            ..CommandEffect::default()
        };
        let inverse = vec![Command::SetMeta {
            key: key.to_owned(),
            value: old_json,
        }];
        Ok((effect, inverse))
    }
}
