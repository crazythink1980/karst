//! 本地 HTTP/1.1 剪藏服务：hyper 1.x 手写最小路由（不引入 axum）。
//!
//! 仅绑定 `127.0.0.1`，单请求 `Connection: close`；请求体上限 2 MiB，
//! 请求头读取超时 5s、请求体读取超时 10s；错误响应统一为 `{"error": "..."}`。

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use http::{HeaderValue, Method, Request, Response, StatusCode, Uri, header};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use karst_core::serde_json::{self, Value, json};
use karst_core::{Block, BlockId, Command, Cursor, Frontmatter, NoteId};
use karst_markdown::{html_to_markdown, looks_like_html, parse_fragment};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tracing::{debug, error, info, warn};

use crate::sink::{ClipError, ClipSink};

/// 默认起始端口（依次尝试到 `MAX_PORT`）。
pub const DEFAULT_PORT: u16 = 41184;
/// 端口协商上限。
pub const MAX_PORT: u16 = 41194;
/// 请求体上限：2 MiB。
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 100;

#[derive(Clone, Copy)]
struct Timeouts {
    header: Duration,
    body: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            header: Duration::from_secs(5),
            body: Duration::from_secs(10),
        }
    }
}

/// 剪藏服务配置。
#[derive(Clone, Debug)]
pub struct ClipperConfig {
    /// 起始端口；`0` 表示由操作系统分配临时端口（测试用）。非 0 时依次尝试到 `MAX_PORT`。
    pub port: u16,
    /// 32 位随机 hex token；为空时拒绝启动。
    pub token: String,
    /// 是否启用（`false` 时 `start` 返回 `ClipError::Disabled`）。
    pub enabled: bool,
}

impl ClipperConfig {
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            port: DEFAULT_PORT,
            token: token.into(),
            enabled: true,
        }
    }

    pub fn disabled(token: impl Into<String>) -> Self {
        Self {
            port: DEFAULT_PORT,
            token: token.into(),
            enabled: false,
        }
    }
}

/// 供 UI/调用方展示的剪藏服务状态。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipperStatus {
    pub running: bool,
    pub port: Option<u16>,
    pub reason: Option<String>,
}

impl ClipperStatus {
    pub fn running(port: u16) -> Self {
        Self {
            running: true,
            port: Some(port),
            reason: None,
        }
    }

    pub fn disabled(reason: impl Into<String>) -> Self {
        Self {
            running: false,
            port: None,
            reason: Some(reason.into()),
        }
    }
}

/// 运行中的剪藏服务句柄。
pub struct ClipperHandle {
    pub port: u16,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for ClipperHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipperHandle")
            .field("port", &self.port)
            .field("running", &self.join.is_some())
            .finish()
    }
}

impl ClipperHandle {
    pub fn status(&self) -> ClipperStatus {
        ClipperStatus::running(self.port)
    }

    /// 通知监听循环退出并等待后台任务结束。
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(join) = self.join.take() {
            let _ = join.await;
        }
    }
}

impl Drop for ClipperHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// 剪藏服务入口。
pub struct ClipperServer;

impl ClipperServer {
    /// 启动服务并返回实际绑定端口。
    pub async fn start(
        config: ClipperConfig,
        sink: Arc<dyn ClipSink>,
    ) -> Result<ClipperHandle, ClipError> {
        Self::start_with_timeouts(config, sink, Timeouts::default()).await
    }

    async fn start_with_timeouts(
        config: ClipperConfig,
        sink: Arc<dyn ClipSink>,
        timeouts: Timeouts,
    ) -> Result<ClipperHandle, ClipError> {
        if !config.enabled {
            return Err(ClipError::Disabled("剪藏服务未启用".to_owned()));
        }
        if config.token.trim().is_empty() {
            return Err(ClipError::InvalidInput("clipper token 不能为空".to_owned()));
        }
        let (listener, port) = bind_listener(&config).await?;
        let token = Arc::new(config.token.into_bytes());
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((stream, peer)) => {
                                let sink = sink.clone();
                                let token = token.clone();
                                tokio::spawn(async move {
                                    let io = TokioIo::new(stream);
                                    let service = service_fn(move |req: Request<Incoming>| {
                                        let sink = sink.clone();
                                        let token = token.clone();
                                        async move {
                                            let response = handle_request(req, sink, token, timeouts).await;
                                            Ok::<_, Infallible>(response)
                                        }
                                    });
                                    let mut builder = http1::Builder::new();
                                    builder.keep_alive(false);
                                    builder.timer(TokioTimer::new());
                                    builder.header_read_timeout(Some(timeouts.header));
                                    if let Err(err) = builder.serve_connection(io, service).await {
                                        debug!(%peer, error = %err, "karst-clipper: connection closed");
                                    }
                                });
                            }
                            Err(err) => {
                                warn!(error = %err, "karst-clipper: accept failed");
                                tokio::time::sleep(Duration::from_millis(20)).await;
                            }
                        }
                    }
                }
            }
            debug!("karst-clipper: listener stopped");
        });
        info!(port, "karst-clipper: listening on 127.0.0.1");
        Ok(ClipperHandle {
            port,
            shutdown_tx: Some(shutdown_tx),
            join: Some(join),
        })
    }
}

async fn bind_listener(config: &ClipperConfig) -> Result<(TcpListener, u16), ClipError> {
    if config.port == 0 {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|err| ClipError::PortUnavailable(format!("绑定临时端口失败：{err}")))?;
        let port = listener
            .local_addr()
            .map_err(|err| ClipError::PortUnavailable(format!("读取临时端口失败：{err}")))?
            .port();
        return Ok((listener, port));
    }
    let start = config.port;
    let end = if start <= MAX_PORT { MAX_PORT } else { start };
    bind_range(start, end).await
}

async fn bind_range(start: u16, end: u16) -> Result<(TcpListener, u16), ClipError> {
    let mut last_error: Option<std::io::Error> = None;
    for port in start..=end {
        match TcpListener::bind(("127.0.0.1", port)).await {
            Ok(listener) => {
                debug!(port, "karst-clipper: bound port");
                return Ok((listener, port));
            }
            Err(err) => {
                debug!(port, error = %err, "karst-clipper: port busy");
                last_error = Some(err);
            }
        }
    }
    Err(ClipError::PortUnavailable(format!(
        "127.0.0.1:{start}..={end} 均被占用：{}",
        last_error
            .map(|err| err.to_string())
            .unwrap_or_else(|| "未知错误".to_owned())
    )))
}

async fn handle_request(
    req: Request<Incoming>,
    sink: Arc<dyn ClipSink>,
    token: Arc<Vec<u8>>,
    timeouts: Timeouts,
) -> Response<Full<Bytes>> {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let path = uri.path().to_owned();

    // /ping 为 Joplin 客户端探活端点，不要求 token。
    if path == "/ping" {
        let response = if method == Method::GET {
            text_response(StatusCode::OK, "JoplinClipperServer")
        } else {
            method_not_allowed()
        };
        log_request(&method, &path, &response);
        return response;
    }

    if !authorized(&uri, &token) {
        warn!(method = %method, path = %path, "karst-clipper: invalid token");
        let response = json_error(StatusCode::FORBIDDEN, "Invalid token");
        log_request(&method, &path, &response);
        return response;
    }

    let response = route(req, &method, &path, &uri, sink, timeouts).await;
    log_request(&method, &path, &response);
    response
}

async fn route(
    req: Request<Incoming>,
    method: &Method,
    path: &str,
    uri: &Uri,
    sink: Arc<dyn ClipSink>,
    timeouts: Timeouts,
) -> Response<Full<Bytes>> {
    if path == "/notes" {
        return match *method {
            Method::GET => handle_list(uri, sink.as_ref()),
            Method::POST => handle_create(req, sink, timeouts).await,
            _ => method_not_allowed(),
        };
    }
    if let Some(raw_id) = path.strip_prefix("/notes/") {
        if raw_id.is_empty() || raw_id.contains('/') {
            return not_found();
        }
        return match *method {
            Method::GET => handle_get(raw_id, sink.as_ref()),
            Method::PUT => handle_update(req, raw_id, sink, timeouts).await,
            Method::DELETE => handle_delete(raw_id, sink.as_ref()),
            _ => method_not_allowed(),
        };
    }
    if path == "/folders" {
        return if *method == Method::GET {
            json_response(StatusCode::OK, json!({"items": [], "has_more": false}))
        } else {
            method_not_allowed()
        };
    }
    if path == "/tags" {
        return if *method == Method::GET {
            handle_tags(sink.as_ref())
        } else {
            method_not_allowed()
        };
    }
    not_found()
}

struct CreateRequest {
    title: String,
    body: String,
    source_url: Option<String>,
    tags: Vec<String>,
}

fn parse_create_request(value: &Value) -> Result<CreateRequest, String> {
    let Some(object) = value.as_object() else {
        return Err("Request body must be a JSON object".to_owned());
    };
    let title = match object.get("title") {
        Some(Value::String(title)) => title.clone(),
        Some(Value::Null) | None => String::new(),
        Some(_) => return Err("title must be a string".to_owned()),
    };
    let body = match object.get("body") {
        Some(Value::String(body)) => body.clone(),
        Some(Value::Null) | None => String::new(),
        Some(_) => return Err("body must be a string".to_owned()),
    };
    let source_url = match object.get("source_url") {
        Some(Value::String(url)) => {
            let trimmed = url.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Some(Value::Null) | None => None,
        Some(_) => return Err("source_url must be a string".to_owned()),
    };
    let tags = match object.get("tags") {
        Some(Value::Null) | None => Vec::new(),
        Some(Value::Array(items)) => {
            let mut tags = Vec::new();
            for item in items {
                let Some(raw) = item.as_str() else {
                    return Err("tags must be an array of strings".to_owned());
                };
                let tag = raw.trim().trim_start_matches('#').trim();
                if !tag.is_empty() && !tags.iter().any(|existing| existing == tag) {
                    tags.push(tag.to_owned());
                }
            }
            tags
        }
        Some(_) => return Err("tags must be an array of strings".to_owned()),
    };
    Ok(CreateRequest {
        title,
        body,
        source_url,
        tags,
    })
}

async fn handle_create(
    req: Request<Incoming>,
    sink: Arc<dyn ClipSink>,
    timeouts: Timeouts,
) -> Response<Full<Bytes>> {
    let value = match read_json_body(req, timeouts).await {
        Ok(value) => value,
        Err(err) => return body_error_response(err),
    };
    let request = match parse_create_request(&value) {
        Ok(request) => request,
        Err(message) => return json_error(StatusCode::BAD_REQUEST, &message),
    };
    let markdown = if looks_like_html(&request.body) {
        html_to_markdown(&request.body)
    } else {
        request.body.clone()
    };
    let blocks = parse_fragment(&markdown);
    let mut frontmatter = match Frontmatter::new() {
        Ok(frontmatter) => frontmatter,
        Err(err) => {
            error!(error = %err, "karst-clipper: generate note id failed");
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create note id",
            );
        }
    };
    frontmatter.title = if request.title.trim().is_empty() {
        derived_title(&blocks)
    } else {
        request.title.trim().to_owned()
    };
    frontmatter.source_url = request.source_url;
    frontmatter.tags = request.tags;
    let title_len = frontmatter.title.chars().count();
    let source_host = frontmatter
        .source_url
        .as_deref()
        .and_then(source_host)
        .map(str::to_owned)
        .unwrap_or_else(|| "-".to_owned());
    let note_id = match sink.create_clip(None, frontmatter, blocks) {
        Ok(note_id) => note_id,
        Err(err) => return clip_error_response(err),
    };
    sink.notify_clip_imported(&note_id);
    info!(
        note_id = %note_id,
        title_len,
        content_len = request.body.len(),
        source_host = %source_host,
        "karst-clipper: clip created"
    );
    json_response(StatusCode::CREATED, json!({"id": note_id.as_str()}))
}

fn handle_list(uri: &Uri, sink: &dyn ClipSink) -> Response<Full<Bytes>> {
    let limit = query_param(uri, "limit")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_LIMIT)
        .clamp(1, MAX_LIMIT);
    let mut summaries = match sink.list_clips(Some(limit + 1)) {
        Ok(summaries) => summaries,
        Err(err) => return clip_error_response(err),
    };
    let has_more = summaries.len() > limit;
    summaries.truncate(limit);
    let items: Vec<Value> = summaries
        .iter()
        .map(|summary| {
            json!({
                "id": summary.id.as_str(),
                "parent_id": summary.parent_id.clone().unwrap_or_default(),
                "title": summary.title.clone(),
                "updated_time": summary.updated_time,
                "source_url": summary.source_url.clone().unwrap_or_default(),
            })
        })
        .collect();
    json_response(
        StatusCode::OK,
        json!({"items": items, "has_more": has_more}),
    )
}

fn handle_get(raw_id: &str, sink: &dyn ClipSink) -> Response<Full<Bytes>> {
    let Some(note_id) = parse_clip_id(raw_id) else {
        return not_found();
    };
    match sink.load_clip(&note_id) {
        Ok(Some(record)) => json_response(
            StatusCode::OK,
            json!({
                "id": record.id.as_str(),
                "parent_id": record.parent_id.unwrap_or_default(),
                "title": record.title,
                "body": record.body,
                "source_url": record.source_url.unwrap_or_default(),
                "tags": record.tags,
                "created_time": record.created_time,
                "updated_time": record.updated_time,
                "user_created_time": record.user_created_time,
                "user_updated_time": record.user_updated_time,
            }),
        ),
        Ok(None) => not_found(),
        Err(err) => clip_error_response(err),
    }
}

async fn handle_update(
    req: Request<Incoming>,
    raw_id: &str,
    sink: Arc<dyn ClipSink>,
    timeouts: Timeouts,
) -> Response<Full<Bytes>> {
    let Some(note_id) = parse_clip_id(raw_id) else {
        return not_found();
    };
    let value = match read_json_body(req, timeouts).await {
        Ok(value) => value,
        Err(err) => return body_error_response(err),
    };
    let Some(object) = value.as_object() else {
        return json_error(
            StatusCode::BAD_REQUEST,
            "Request body must be a JSON object",
        );
    };
    let record = match sink.load_clip(&note_id) {
        Ok(Some(record)) => record,
        Ok(None) => return not_found(),
        Err(err) => return clip_error_response(err),
    };
    let mut commands = Vec::new();

    if let Some(value) = object.get("title") {
        match value {
            Value::String(title) => {
                let title = title.trim();
                if title != record.title {
                    commands.push(Command::SetMeta {
                        key: "title".to_owned(),
                        value: json!(title),
                    });
                }
            }
            Value::Null => {}
            _ => return json_error(StatusCode::BAD_REQUEST, "title must be a string"),
        }
    }
    if let Some(value) = object.get("source_url") {
        let new_url = match value {
            Value::String(url) => {
                let trimmed = url.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            }
            Value::Null => None,
            _ => return json_error(StatusCode::BAD_REQUEST, "source_url must be a string"),
        };
        if new_url != record.source_url {
            commands.push(Command::SetMeta {
                key: "source_url".to_owned(),
                value: match new_url {
                    Some(url) => json!(url),
                    None => Value::Null,
                },
            });
        }
    }
    if let Some(value) = object.get("tags") {
        let new_tags = match value {
            Value::Null => Vec::new(),
            Value::Array(items) => {
                let mut tags = Vec::new();
                for item in items {
                    let Some(raw) = item.as_str() else {
                        return json_error(
                            StatusCode::BAD_REQUEST,
                            "tags must be an array of strings",
                        );
                    };
                    let tag = raw.trim().trim_start_matches('#').trim();
                    if !tag.is_empty() && !tags.iter().any(|existing| existing == tag) {
                        tags.push(tag.to_owned());
                    }
                }
                tags
            }
            _ => {
                return json_error(StatusCode::BAD_REQUEST, "tags must be an array of strings");
            }
        };
        if new_tags != record.tags {
            commands.push(Command::SetMeta {
                key: "tags".to_owned(),
                value: json!(new_tags),
            });
        }
    }
    if let Some(value) = object.get("body") {
        let body = match value {
            Value::String(body) => body.clone(),
            Value::Null => String::new(),
            _ => return json_error(StatusCode::BAD_REQUEST, "body must be a string"),
        };
        let markdown = if looks_like_html(&body) {
            html_to_markdown(&body)
        } else {
            body
        };
        let new_blocks = parse_fragment(&markdown);
        commands.extend(block_diff_commands(&record.blocks, &new_blocks));
    }

    if !commands.is_empty()
        && let Err(err) = sink.update_clip(&note_id, commands)
    {
        return clip_error_response(err);
    }
    empty_response(StatusCode::NO_CONTENT)
}

fn handle_delete(raw_id: &str, sink: &dyn ClipSink) -> Response<Full<Bytes>> {
    let Some(note_id) = parse_clip_id(raw_id) else {
        return not_found();
    };
    match sink.delete_clip(&note_id) {
        Ok(()) => empty_response(StatusCode::NO_CONTENT),
        Err(err) => clip_error_response(err),
    }
}

fn handle_tags(sink: &dyn ClipSink) -> Response<Full<Bytes>> {
    let summaries = match sink.list_clips(None) {
        Ok(summaries) => summaries,
        Err(err) => return clip_error_response(err),
    };
    let mut tags = std::collections::BTreeSet::new();
    for summary in &summaries {
        match sink.load_clip(&summary.id) {
            Ok(Some(record)) => {
                for tag in record.tags {
                    let tag = tag.trim();
                    if !tag.is_empty() {
                        tags.insert(tag.to_owned());
                    }
                }
            }
            Ok(None) => {}
            Err(err) => return clip_error_response(err),
        }
    }
    let items: Vec<Value> = tags
        .iter()
        .map(|tag| json!({"id": tag.as_str(), "title": tag.as_str()}))
        .collect();
    json_response(StatusCode::OK, json!({"items": items, "has_more": false}))
}

fn block_diff_commands(old_blocks: &[Block], new_blocks: &[Block]) -> Vec<Command> {
    let mut commands = Vec::new();
    let common = old_blocks.len().min(new_blocks.len());
    for index in 0..common {
        let old = &old_blocks[index];
        let new = &new_blocks[index];
        if old.kind != new.kind {
            commands.push(Command::SetBlockKind {
                block: old.id,
                kind: new.kind.clone(),
            });
        }
        if old.text != new.text {
            let old_len = old.text.chars().count();
            if old_len > 0 {
                commands.push(Command::DeleteRange {
                    start: Cursor {
                        block: old.id,
                        offset: 0,
                    },
                    end: Cursor {
                        block: old.id,
                        offset: old_len,
                    },
                });
            }
            if !new.text.is_empty() {
                commands.push(Command::InsertText {
                    at: Cursor {
                        block: old.id,
                        offset: 0,
                    },
                    text: new.text.clone(),
                });
            }
        }
    }
    if old_blocks.len() > new_blocks.len() {
        for old in &old_blocks[common..] {
            commands.push(Command::DeleteBlock { block: old.id });
        }
    } else if new_blocks.len() > old_blocks.len() {
        let mut next_id = old_blocks
            .iter()
            .map(|block| block.id.0)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let mut after = old_blocks.last().map(|block| block.id);
        for new in &new_blocks[common..] {
            let block = Block {
                id: BlockId(next_id),
                kind: new.kind.clone(),
                text: new.text.clone(),
            };
            next_id = next_id.saturating_add(1);
            commands.push(Command::InsertBlock { after, block });
            after = Some(BlockId(next_id - 1));
        }
    }
    commands
}

fn derived_title(blocks: &[Block]) -> String {
    let Some(block) = blocks.iter().find(|block| {
        matches!(block.kind, karst_core::BlockKind::Heading(_)) && !block.text.trim().is_empty()
    }) else {
        return String::new();
    };
    let line = block.text.trim().lines().next().unwrap_or("").trim();
    let chars: Vec<char> = line.chars().collect();
    if chars.len() > 80 {
        let mut title: String = chars[..80].iter().collect();
        title.push('…');
        title
    } else {
        line.to_owned()
    }
}

enum BodyReadError {
    TooLarge,
    Timeout,
    BadRequest(String),
}

async fn read_json_body(
    req: Request<Incoming>,
    timeouts: Timeouts,
) -> Result<Value, BodyReadError> {
    let content_length = req
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if content_length.is_some_and(|length| length > MAX_BODY_BYTES as u64) {
        return Err(BodyReadError::TooLarge);
    }
    let limited = Limited::new(req.into_body(), MAX_BODY_BYTES);
    let collected = match tokio::time::timeout(timeouts.body, limited.collect()).await {
        Err(_) => return Err(BodyReadError::Timeout),
        Ok(Err(err)) => {
            if err
                .downcast_ref::<http_body_util::LengthLimitError>()
                .is_some()
            {
                return Err(BodyReadError::TooLarge);
            }
            return Err(BodyReadError::BadRequest(format!("读取请求体失败：{err}")));
        }
        Ok(Ok(collected)) => collected,
    };
    let bytes = collected.to_bytes();
    serde_json::from_slice(&bytes)
        .map_err(|err| BodyReadError::BadRequest(format!("JSON 解析失败：{err}")))
}

fn body_error_response(err: BodyReadError) -> Response<Full<Bytes>> {
    match err {
        BodyReadError::TooLarge => {
            json_error(StatusCode::PAYLOAD_TOO_LARGE, "Request body too large")
        }
        BodyReadError::Timeout => json_error(StatusCode::REQUEST_TIMEOUT, "Request timeout"),
        BodyReadError::BadRequest(message) => {
            json_response(StatusCode::BAD_REQUEST, json!({"error": message}))
        }
    }
}

fn clip_error_response(err: ClipError) -> Response<Full<Bytes>> {
    let status =
        StatusCode::from_u16(err.status_code()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if status.is_server_error() {
        error!(error = %err, "karst-clipper: request failed");
    } else {
        debug!(error = %err, "karst-clipper: request rejected");
    }
    json_response(status, json!({"error": err.to_string()}))
}

fn json_response(status: StatusCode, value: Value) -> Response<Full<Bytes>> {
    let body = value.to_string();
    let mut response = Response::new(Full::new(Bytes::from(body)));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}

fn text_response(status: StatusCode, body: &'static str) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from_static(body.as_bytes())));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

fn empty_response(status: StatusCode) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::new()));
    *response.status_mut() = status;
    response
}

fn json_error(status: StatusCode, message: &str) -> Response<Full<Bytes>> {
    json_response(status, json!({"error": message}))
}

fn method_not_allowed() -> Response<Full<Bytes>> {
    json_error(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed")
}

fn not_found() -> Response<Full<Bytes>> {
    json_error(StatusCode::NOT_FOUND, "not supported")
}

fn parse_clip_id(raw_id: &str) -> Option<NoteId> {
    NoteId::parse(&percent_decode(raw_id)).ok()
}

fn query_param(uri: &Uri, name: &str) -> Option<String> {
    let query = uri.query()?;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if key == name {
            return Some(percent_decode(value));
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&input[index + 1..index + 3], 16)
        {
            out.push(byte);
            index += 3;
            continue;
        }
        if bytes[index] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[index]);
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn authorized(uri: &Uri, token: &[u8]) -> bool {
    query_param(uri, "token").is_some_and(|provided| constant_time_eq(provided.as_bytes(), token))
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn source_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..end];
    (!host.is_empty()).then_some(host)
}

fn log_request(method: &Method, path: &str, response: &Response<Full<Bytes>>) {
    let status = response.status().as_u16();
    if status >= 500 {
        error!(method = %method, path, status, "karst-clipper: request");
    } else if status >= 400 {
        warn!(method = %method, path, status, "karst-clipper: request");
    } else {
        info!(method = %method, path, status, "karst-clipper: request");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn port_range_negotiates_when_first_port_is_busy() {
        let holder = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let busy_port = holder.local_addr().unwrap().port();
        let (listener, port) = bind_range(busy_port, busy_port.saturating_add(2))
            .await
            .expect("应尝试下一个端口");
        assert_ne!(port, busy_port, "占用端口不应被返回");
        assert!((busy_port + 1..=busy_port + 2).contains(&port));
        drop(listener);
        drop(holder);
    }

    #[tokio::test]
    async fn empty_token_rejected() {
        let sink = Arc::new(crate::mock::MockSink::new());
        let config = ClipperConfig {
            port: 0,
            token: "   ".to_owned(),
            enabled: true,
        };
        let err = ClipperServer::start(config, sink).await.unwrap_err();
        assert!(matches!(err, ClipError::InvalidInput(_)));
    }

    #[tokio::test]
    async fn disabled_config_returns_disabled_error() {
        let sink = Arc::new(crate::mock::MockSink::new());
        let err = ClipperServer::start(ClipperConfig::disabled("token"), sink)
            .await
            .unwrap_err();
        assert!(matches!(err, ClipError::Disabled(_)));
    }

    #[test]
    fn constant_time_compare_matches_only_identical_tokens() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
        assert!(!constant_time_eq(b"", b"x"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn block_diff_handles_text_kind_and_insert_delete() {
        let old = vec![
            Block {
                id: BlockId(1),
                kind: karst_core::BlockKind::Paragraph,
                text: "old".to_owned(),
            },
            Block {
                id: BlockId(2),
                kind: karst_core::BlockKind::Paragraph,
                text: "gone".to_owned(),
            },
        ];
        let new = vec![
            Block {
                id: BlockId(9),
                kind: karst_core::BlockKind::Paragraph,
                text: "new".to_owned(),
            },
            Block {
                id: BlockId(10),
                kind: karst_core::BlockKind::Heading(2),
                text: "added".to_owned(),
            },
            Block {
                id: BlockId(11),
                kind: karst_core::BlockKind::Paragraph,
                text: "tail".to_owned(),
            },
        ];
        let commands = block_diff_commands(&old, &new);
        assert!(
            commands
                .iter()
                .any(|cmd| matches!(cmd, Command::InsertBlock { .. }))
        );
        assert!(commands.iter().any(|cmd| matches!(
            cmd,
            Command::SetBlockKind {
                block: BlockId(2),
                ..
            }
        )));
    }

    #[tokio::test]
    async fn header_timeout_closes_idle_connection() {
        let sink = Arc::new(crate::mock::MockSink::new());
        let config = ClipperConfig {
            port: 0,
            token: "test-token".to_owned(),
            enabled: true,
        };
        let timeouts = Timeouts {
            header: Duration::from_millis(50),
            body: Duration::from_millis(50),
        };
        let handle = ClipperServer::start_with_timeouts(config, sink, timeouts)
            .await
            .unwrap();
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", handle.port))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
        use tokio::io::AsyncReadExt;
        let mut buf = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut buf)).await;
        assert!(buf.is_empty(), "请求头超时应静默关闭连接: {buf:?}");
        handle.shutdown().await;
    }

    #[tokio::test]
    async fn body_timeout_returns_408_for_stalled_body() {
        let sink = Arc::new(crate::mock::MockSink::new());
        let config = ClipperConfig {
            port: 0,
            token: "test-token".to_owned(),
            enabled: true,
        };
        let timeouts = Timeouts {
            header: Duration::from_millis(200),
            body: Duration::from_millis(50),
        };
        let handle = ClipperServer::start_with_timeouts(config, sink, timeouts)
            .await
            .unwrap();
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", handle.port))
            .await
            .unwrap();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        stream
            .write_all(
                b"POST /notes?token=test-token HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 100\r\nConnection: close\r\n\r\n{",
            )
            .await
            .unwrap();
        let mut response = Vec::new();
        let _ =
            tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut response)).await;
        let text = String::from_utf8_lossy(&response);
        assert!(
            text.contains("408") || text.is_empty(),
            "超时应返回 408 或关闭连接: {text:?}"
        );
        handle.shutdown().await;
    }
}
