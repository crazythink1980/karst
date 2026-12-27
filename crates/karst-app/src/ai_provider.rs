//! M7b：AI 模型适配（Ollama / OpenAI 兼容远程 / Mock）与后台提案生成。
//!
//! - HTTP 传输放在 `karst-app`（复用已确认的 `reqwest 0.13.5` + rustls）；
//! - 提示词与严格 JSON 解析/命令白名单在 `karst-ai`（仅依赖 `karst-core`）；
//! - 本模块只读取配置/笔记并生成 `AiProposal`，不写文件；写入仍走 UI 确认层。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use karst_ai::{
    AiError, AiProvider, AiRequest, MockProvider, build_clip_layout_prompt,
    parse_proposal_response, validate_proposal,
};
use karst_core::serde_json::{self, Value, json};
use karst_core::{AiProposal, AiSource, Document, NoteId, ProposalId};
use karst_index::IndexDb;
use karst_ui::BackendEvent;
use karst_vault::{AiSettings, Vault};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};

use crate::gate::StartupGate;

const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
const GENERATE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProviderChoice {
    Off,
    Mock,
    Ollama {
        host: String,
        model: String,
    },
    Remote {
        base_url: String,
        model: String,
        api_key: String,
    },
}

pub(crate) fn provider_from_settings(settings: &AiSettings) -> ProviderChoice {
    match settings.provider.trim().to_ascii_lowercase().as_str() {
        "ollama" => ProviderChoice::Ollama {
            host: {
                let host = settings.ollama_host.trim();
                if host.is_empty() {
                    "http://127.0.0.1:11434".to_owned()
                } else {
                    host.to_owned()
                }
            },
            model: settings.ollama_model.trim().to_owned(),
        },
        "remote" => ProviderChoice::Remote {
            base_url: settings.remote_base_url.trim().to_owned(),
            model: settings.remote_model.trim().to_owned(),
            api_key: settings.remote_api_key.trim().to_owned(),
        },
        "mock" => ProviderChoice::Mock,
        _ => ProviderChoice::Off,
    }
}

/// 生成提案（`Ok(None)` 表示模型明确没有建议）。
pub(crate) async fn generate_proposal(
    settings: &AiSettings,
    note_id: NoteId,
    proposal_id: ProposalId,
    document: Document,
) -> Result<Option<AiProposal>, AiError> {
    let result = match provider_from_settings(settings) {
        ProviderChoice::Off => {
            return Err(AiError::Unavailable("AI 未配置".to_owned()));
        }
        ProviderChoice::Mock => {
            MockProvider.propose(&AiRequest::new(note_id, proposal_id, document))
        }
        ProviderChoice::Ollama { host, model } => {
            ollama_propose(&host, &model, proposal_id, &document).await
        }
        ProviderChoice::Remote {
            base_url,
            model,
            api_key,
        } => remote_propose(&base_url, &model, &api_key, proposal_id, &document).await,
    };
    match result {
        Ok(Some(proposal)) => {
            validate_proposal(&proposal)?;
            Ok(Some(proposal))
        }
        Ok(None) => Ok(None),
        Err(err) => Err(err),
    }
}

/// `App::submit(RequestAiProposal)` 的异步上下文（避免把后台依赖逐项作为函数参数）。
pub(crate) struct AiRuntime {
    pub vault: Vault,
    pub index: Arc<Mutex<IndexDb>>,
    pub known_hashes: Arc<Mutex<HashMap<NoteId, u64>>>,
    pub startup: Arc<StartupGate>,
    pub events: Arc<Mutex<Vec<BackendEvent>>>,
    pub proposal_seq: Arc<AtomicU64>,
}

impl AiRuntime {
    pub(crate) async fn handle_request(self, note_id: NoteId, auto: bool) {
        let AiRuntime {
            vault,
            index,
            known_hashes,
            startup,
            events,
            proposal_seq,
        } = self;
        let settings = match vault.config_read() {
            Ok(Some(config)) => config.ai,
            Ok(None) => AiSettings::default(),
            Err(err) => {
                push_unavailable(&events, &note_id, format!("读取 AI 配置失败：{err}"));
                return;
            }
        };
        let choice = provider_from_settings(&settings);
        if auto && (!settings.auto_on_clip || matches!(choice, ProviderChoice::Off)) {
            // M7-7：未配置模型或关闭自动建议时静默 no-op。
            return;
        }
        if matches!(choice, ProviderChoice::Off) {
            push_unavailable(&events, &note_id, "AI 未配置".to_owned());
            return;
        }

        let vault_load = vault.clone();
        let index_load = index.clone();
        let hashes_load = known_hashes.clone();
        let startup_load = startup.clone();
        let note_load = note_id.clone();
        let load = tokio::task::spawn_blocking(move || -> Result<Document, String> {
            startup_load.wait().map_err(|err| err.to_string())?;
            let path = vault_load
                .note_path_for_id(&note_load)
                .map_err(|err| err.to_string())?
                .ok_or_else(|| "找不到笔记".to_owned())?;
            let (document, _alloc) =
                crate::backend::load_note(&vault_load, &index_load, &hashes_load, &path)
                    .map_err(|err| err.to_string())?;
            Ok(document)
        })
        .await;
        let document = match load {
            Ok(Ok(document)) => document,
            Ok(Err(reason)) => {
                push_unavailable(&events, &note_id, reason);
                return;
            }
            Err(_) => {
                push_unavailable(&events, &note_id, "加载笔记任务失败".to_owned());
                return;
            }
        };
        let proposal_id = ProposalId::new(proposal_seq.fetch_add(1, Ordering::SeqCst));
        match generate_proposal(&settings, note_id.clone(), proposal_id, document).await {
            Ok(Some(proposal)) => {
                events
                    .lock()
                    .expect("events 锁可用")
                    .push(BackendEvent::AiProposalReady { note_id, proposal });
            }
            Ok(None) => {
                if !auto {
                    push_unavailable(&events, &note_id, "没有可应用的 AI 建议".to_owned());
                }
            }
            Err(err) => push_unavailable(&events, &note_id, err.to_string()),
        }
    }
}

fn push_unavailable(events: &Arc<Mutex<Vec<BackendEvent>>>, note_id: &NoteId, reason: String) {
    events
        .lock()
        .expect("events 锁可用")
        .push(BackendEvent::AiProposalUnavailable {
            note_id: note_id.clone(),
            reason,
        });
}

fn http_client() -> Result<reqwest::Client, AiError> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .timeout(GENERATE_TIMEOUT)
        .build()
        .map_err(|_| AiError::Unavailable("HTTP 客户端初始化失败".to_owned()))
}

fn map_request_error(err: reqwest::Error, label: &str) -> AiError {
    if err.is_timeout() {
        AiError::Timeout
    } else {
        AiError::Unavailable(format!("{label} 请求失败"))
    }
}

async fn ollama_propose(
    host: &str,
    model: &str,
    proposal_id: ProposalId,
    document: &Document,
) -> Result<Option<AiProposal>, AiError> {
    let host = host.trim().trim_end_matches('/');
    if host.is_empty() {
        return Err(AiError::Unavailable("Ollama 地址为空".to_owned()));
    }
    let client = http_client()?;
    let probe = tokio::time::timeout(PROBE_TIMEOUT, client.get(format!("{host}/api/tags")).send())
        .await
        .map_err(|_| AiError::Unavailable("Ollama 探测超时".to_owned()))?
        .map_err(|_| AiError::Unavailable("Ollama 不可用".to_owned()))?;
    if !probe.status().is_success() {
        return Err(AiError::Unavailable(format!(
            "Ollama 探测失败（HTTP {}）",
            probe.status().as_u16()
        )));
    }
    let probe_text = probe
        .text()
        .await
        .map_err(|_| AiError::Unavailable("读取 Ollama 模型列表失败".to_owned()))?;
    let probe_value: Value = serde_json::from_str(&probe_text)
        .map_err(|_| AiError::Unavailable("Ollama 模型列表无效".to_owned()))?;
    let models: Vec<String> = probe_value["models"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["name"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let model = if model.trim().is_empty() {
        models
            .into_iter()
            .next()
            .ok_or_else(|| AiError::Unavailable("Ollama 未提供可用模型".to_owned()))?
    } else {
        model.trim().to_owned()
    };

    let prompt = build_clip_layout_prompt(document);
    let body = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": prompt.system},
            {"role": "user", "content": prompt.user}
        ],
        "stream": false,
        "format": "json"
    });
    let body_bytes = serde_json::to_vec(&body)
        .map_err(|_| AiError::Unavailable("序列化 Ollama 请求失败".to_owned()))?;
    let response = client
        .post(format!("{host}/api/chat"))
        .header(CONTENT_TYPE, "application/json")
        .body(body_bytes)
        .send()
        .await
        .map_err(|err| map_request_error(err, "Ollama"))?;
    if !response.status().is_success() {
        return Err(AiError::Unavailable(format!(
            "Ollama 请求失败（HTTP {}）",
            response.status().as_u16()
        )));
    }
    let text = response
        .text()
        .await
        .map_err(|_| AiError::Unavailable("读取 Ollama 响应失败".to_owned()))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| AiError::InvalidOutput("Ollama 响应不是 JSON".to_owned()))?;
    let content = value["message"]["content"]
        .as_str()
        .or_else(|| value["response"].as_str())
        .ok_or_else(|| AiError::InvalidOutput("Ollama 响应缺少文本内容".to_owned()))?;
    let source = AiSource::Ollama {
        host: host.to_owned(),
        model: model.clone(),
    };
    parse_proposal_response(content, proposal_id, source, document)
}

async fn remote_propose(
    base_url: &str,
    model: &str,
    api_key: &str,
    proposal_id: ProposalId,
    document: &Document,
) -> Result<Option<AiProposal>, AiError> {
    let base_url = base_url.trim().trim_end_matches('/');
    let model = model.trim();
    if base_url.is_empty() || model.is_empty() {
        return Err(AiError::Unavailable(
            "远程 AI 未配置完整（Base URL 与模型）".to_owned(),
        ));
    }
    let client = http_client()?;
    let prompt = build_clip_layout_prompt(document);
    let body = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": prompt.system},
            {"role": "user", "content": prompt.user}
        ],
        "temperature": 0.1,
        "stream": false
    });
    let body_bytes = serde_json::to_vec(&body)
        .map_err(|_| AiError::Unavailable("序列化远程 AI 请求失败".to_owned()))?;
    let mut request = client
        .post(format!("{base_url}/chat/completions"))
        .header(CONTENT_TYPE, "application/json");
    if !api_key.trim().is_empty() {
        request = request.header(AUTHORIZATION, format!("Bearer {}", api_key.trim()));
    }
    let response = request
        .body(body_bytes)
        .send()
        .await
        .map_err(|err| map_request_error(err, "远程 AI"))?;
    if !response.status().is_success() {
        return Err(AiError::Unavailable(format!(
            "远程 AI 请求失败（HTTP {}）",
            response.status().as_u16()
        )));
    }
    let text = response
        .text()
        .await
        .map_err(|_| AiError::Unavailable("读取远程 AI 响应失败".to_owned()))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| AiError::InvalidOutput("远程 AI 响应不是 JSON".to_owned()))?;
    let content = value["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| {
            AiError::InvalidOutput("远程 AI 响应缺少 choices[0].message.content".to_owned())
        })?;
    let source = AiSource::Remote {
        provider: "openai-compatible".to_owned(),
        model: model.to_owned(),
    };
    parse_proposal_response(content, proposal_id, source, document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn test_document() -> Document {
        Document {
            meta: karst_core::Frontmatter::default(),
            blocks: vec![karst_core::Block {
                id: karst_core::BlockId(1),
                kind: karst_core::BlockKind::Heading(2),
                text: "标题".to_owned(),
            }],
        }
    }

    fn spawn_http_server(
        responses: Vec<String>,
    ) -> (String, Arc<Mutex<Vec<String>>>, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = requests.clone();
        let handle = std::thread::spawn(move || {
            for response_body in responses {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut data = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    let n = stream.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = data.windows(4).position(|window| window == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&data[..pos]);
                        let len = head
                            .lines()
                            .find_map(|line| {
                                let lower = line.to_ascii_lowercase();
                                lower
                                    .strip_prefix("content-length:")
                                    .and_then(|value| value.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if data.len() >= pos + 4 + len {
                            break;
                        }
                    }
                }
                captured
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&data).into_owned());
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    response_body.len(),
                    response_body
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (
            format!("http://127.0.0.1:{}", addr.port()),
            requests,
            handle,
        )
    }

    #[tokio::test]
    async fn off_provider_returns_unavailable() {
        let err = generate_proposal(
            &AiSettings::default(),
            NoteId::generate().unwrap(),
            ProposalId::new(1),
            test_document(),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, AiError::Unavailable(_)), "err={err:?}");
    }

    #[tokio::test]
    async fn ollama_provider_probes_and_parses_structured_proposal() {
        let proposal_json = json!({
            "summary": "规范标题层级",
            "commands": [{"op": "set_block_kind", "block": 1, "kind": {"heading": 1}}]
        })
        .to_string();
        let chat = json!({
            "message": {"content": format!("```json\n{proposal_json}\n```")}
        })
        .to_string();
        let tags = json!({"models": [{"name": "test-model"}]}).to_string();
        let (base, requests, server) = spawn_http_server(vec![tags, chat]);
        let settings = AiSettings {
            provider: "ollama".to_owned(),
            ollama_host: base.clone(),
            ollama_model: "test-model".to_owned(),
            ..AiSettings::default()
        };
        let document = test_document();
        let note_id = document.meta.id.clone();
        let proposal = generate_proposal(&settings, note_id, ProposalId::new(2), document)
            .await
            .unwrap()
            .expect("应生成提案");
        assert!(matches!(
            proposal.source,
            AiSource::Ollama { ref host, ref model } if host == &base && model == "test-model"
        ));
        assert!(proposal.commands.iter().any(|cmd| matches!(
            cmd,
            karst_core::Command::SetBlockKind {
                block: karst_core::BlockId(1),
                kind: karst_core::BlockKind::Heading(1)
            }
        )));
        server.join().unwrap();
        let captured = requests.lock().unwrap();
        assert_eq!(captured.len(), 2);
        assert!(captured[0].starts_with("GET /api/tags "), "{}", captured[0]);
        assert!(
            captured[1].starts_with("POST /api/chat "),
            "{}",
            captured[1]
        );
        assert!(captured[1].contains("test-model"));
    }

    #[tokio::test]
    async fn remote_provider_sends_bearer_and_parses_proposal() {
        let proposal_json = json!({
            "summary": "补充标签",
            "commands": [{"op": "set_meta", "key": "tags", "value": ["剪藏", "ai"]}]
        })
        .to_string();
        let response = json!({
            "choices": [{"message": {"content": proposal_json}}]
        })
        .to_string();
        let (base, requests, server) = spawn_http_server(vec![response]);
        let settings = AiSettings {
            provider: "remote".to_owned(),
            remote_base_url: format!("{base}/v1"),
            remote_model: "remote-model".to_owned(),
            remote_api_key: "secret-key".to_owned(),
            ..AiSettings::default()
        };
        let document = test_document();
        let note_id = document.meta.id.clone();
        let proposal = generate_proposal(&settings, note_id, ProposalId::new(3), document)
            .await
            .unwrap()
            .expect("应生成提案");
        assert!(matches!(
            proposal.source,
            AiSource::Remote { ref provider, ref model }
                if provider == "openai-compatible" && model == "remote-model"
        ));
        assert!(proposal.commands.iter().any(|cmd| matches!(
            cmd,
            karst_core::Command::SetMeta { key, value }
                if key == "tags" && value == &json!(["剪藏", "ai"])
        )));
        server.join().unwrap();
        let captured = requests.lock().unwrap();
        assert_eq!(captured.len(), 1);
        assert!(
            captured[0].starts_with("POST /v1/chat/completions "),
            "{}",
            captured[0]
        );
        assert!(
            captured[0]
                .to_ascii_lowercase()
                .contains("bearer secret-key"),
            "应携带 Bearer key"
        );
    }

    #[tokio::test]
    async fn invalid_model_output_returns_invalid_output() {
        let chat = json!({"message": {"content": "不是 JSON"}}).to_string();
        let tags = json!({"models": [{"name": "test-model"}]}).to_string();
        let (base, _requests, server) = spawn_http_server(vec![tags, chat]);
        let settings = AiSettings {
            provider: "ollama".to_owned(),
            ollama_host: base,
            ollama_model: "test-model".to_owned(),
            ..AiSettings::default()
        };
        let document = test_document();
        let note_id = document.meta.id.clone();
        let err = generate_proposal(&settings, note_id, ProposalId::new(4), document)
            .await
            .unwrap_err();
        assert!(matches!(err, AiError::InvalidOutput(_)), "err={err:?}");
        server.join().unwrap();
    }
}
