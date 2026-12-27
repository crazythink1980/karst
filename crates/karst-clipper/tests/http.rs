//! M6a 剪藏桥 HTTP 集成测试：真实 TcpListener + 最小 HTTP/1.1 客户端。

use std::sync::Arc;
use std::time::Duration;

use karst_core::serde_json;

use karst_clipper::{
    ClipFolder, ClipSink, ClipperConfig, ClipperHandle, ClipperServer, MockSink, UNFILED_FOLDER_ID,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

struct TestServer {
    handle: ClipperHandle,
    sink: Arc<MockSink>,
}

impl TestServer {
    async fn start() -> Self {
        let sink = Arc::new(MockSink::new());
        let config = ClipperConfig {
            port: 0,
            token: TOKEN.to_owned(),
            enabled: true,
        };
        let handle = ClipperServer::start(config, sink.clone()).await.unwrap();
        Self { handle, sink }
    }

    async fn stop(self) {
        self.handle.shutdown().await;
    }
}

struct HttpResponse {
    status: u16,
    body: String,
}

async fn raw_request(port: u16, raw: &[u8]) -> HttpResponse {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(raw).await.unwrap();
    let mut response = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(3), stream.read_to_end(&mut response)).await;
    let text = String::from_utf8_lossy(&response);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    HttpResponse {
        status,
        body: body.to_owned(),
    }
}

async fn request(port: u16, method: &str, path: &str, body: Option<&str>) -> HttpResponse {
    let body = body.unwrap_or("");
    let mut raw =
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
    if body.is_empty() && method != "POST" && method != "PUT" {
        raw.push_str("\r\n");
    } else {
        raw.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ));
    }
    raw_request(port, raw.as_bytes()).await
}

#[tokio::test]
async fn ping_is_unauthenticated_plain_text() {
    let server = TestServer::start().await;
    let port = server.handle.port;
    let response = request(port, "GET", "/ping", None).await;
    assert_eq!(response.status, 200);
    assert_eq!(response.body, "JoplinClipperServer");
    server.stop().await;
}

#[tokio::test]
async fn notes_require_valid_token() {
    let server = TestServer::start().await;
    let port = server.handle.port;

    let missing = request(port, "POST", "/notes", Some(r#"{"title":"x","body":"y"}"#)).await;
    assert_eq!(missing.status, 403);
    assert!(missing.body.contains("Invalid token"), "{}", missing.body);

    let wrong = request(
        port,
        "POST",
        "/notes?token=wrong",
        Some(r#"{"title":"x","body":"y"}"#),
    )
    .await;
    assert_eq!(wrong.status, 403);

    let list = request(port, "GET", "/notes", None).await;
    assert_eq!(list.status, 403);

    server.stop().await;
}

#[tokio::test]
async fn create_note_from_markdown_and_html() {
    let server = TestServer::start().await;
    let port = server.handle.port;

    let response = request(
        port,
        "POST",
        &format!("/notes?token={TOKEN}"),
        Some(
            r##"{"title":"Test","body":"# Hello\n\n- item","source_url":"https://example.com/a?b=1","tags":["#rust","设计","rust"," "],"parent_id":"ignored"}"##,
        ),
    )
    .await;
    assert_eq!(response.status, 201, "body={}", response.body);
    let value: serde_json::Value = serde_json::from_str(&response.body).unwrap();
    let id = value["id"].as_str().expect("应返回 id").to_owned();
    assert_eq!(id.len(), 32, "id 应为 32 位 hex: {id}");

    let stored = server
        .sink
        .stored(&karst_core::NoteId::parse(&id).unwrap())
        .unwrap();
    assert_eq!(stored.0.title, "Test");
    assert_eq!(
        stored.0.source_url.as_deref(),
        Some("https://example.com/a?b=1")
    );
    assert_eq!(stored.0.tags, vec!["rust".to_owned(), "设计".to_owned()]);
    assert!(!stored.1.is_empty());
    assert_eq!(
        server.sink.imported_ids(),
        vec![karst_core::NoteId::parse(&id).unwrap()]
    );

    let html = request(
        port,
        "POST",
        &format!("/notes?token={TOKEN}"),
        Some(
            r#"{"body":"<div><h1>HTML Title</h1><p>Hello <strong>bold</strong></p><script>alert(1)</script><div style=\"display:none\">hidden</div></div>"}"#,
        ),
    )
    .await;
    assert_eq!(html.status, 201, "body={}", html.body);
    let value: serde_json::Value = serde_json::from_str(&html.body).unwrap();
    let html_id = value["id"].as_str().expect("应返回 id").to_owned();
    let stored = server
        .sink
        .stored(&karst_core::NoteId::parse(&html_id).unwrap())
        .unwrap();
    assert_eq!(stored.0.title, "HTML Title", "无 title 时应取首个 Heading");
    assert!(
        !stored.1.iter().any(|block| block.text.contains("alert")),
        "HTML script 内容不应入库: {:?}",
        stored.1
    );
    assert!(
        !stored.1.iter().any(|block| block.text.contains("hidden")),
        "HTML 隐藏元素不应入库: {:?}",
        stored.1
    );
    server.stop().await;
}

#[tokio::test]
async fn list_get_update_delete_flow() {
    let server = TestServer::start().await;
    let port = server.handle.port;

    let first = request(
        port,
        "POST",
        &format!("/notes?token={TOKEN}"),
        Some(r##"{"title":"First","body":"# One\n\nbody","source_url":"https://example.com/1","tags":["a"]}"##),
    )
    .await;
    assert_eq!(first.status, 201);
    let first_id = serde_json::from_str::<serde_json::Value>(&first.body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let second = request(
        port,
        "POST",
        &format!("/notes?token={TOKEN}"),
        Some(r###"{"title":"Second","body":"## Two","tags":["b"]}"###),
    )
    .await;
    assert_eq!(second.status, 201);

    let list = request(port, "GET", &format!("/notes?token={TOKEN}&limit=1"), None).await;
    assert_eq!(list.status, 200, "body={}", list.body);
    let value: serde_json::Value = serde_json::from_str(&list.body).unwrap();
    assert_eq!(value["items"].as_array().unwrap().len(), 1);
    assert_eq!(value["has_more"], true);

    let list_all = request(port, "GET", &format!("/notes?token={TOKEN}"), None).await;
    let value: serde_json::Value = serde_json::from_str(&list_all.body).unwrap();
    assert_eq!(value["items"].as_array().unwrap().len(), 2);
    assert_eq!(value["has_more"], false);

    let single = request(
        port,
        "GET",
        &format!("/notes/{first_id}?token={TOKEN}"),
        None,
    )
    .await;
    assert_eq!(single.status, 200, "body={}", single.body);
    let value: serde_json::Value = serde_json::from_str(&single.body).unwrap();
    assert_eq!(value["id"], first_id);
    assert_eq!(value["title"], "First");
    assert_eq!(value["source_url"], "https://example.com/1");
    assert!(value["created_time"].as_i64().unwrap() > 0);
    assert!(value["updated_time"].as_i64().unwrap() > 0);
    assert_eq!(value["user_created_time"], value["created_time"]);
    assert_eq!(value["user_updated_time"], value["updated_time"]);

    let put = request(
        port,
        "PUT",
        &format!("/notes/{first_id}?token={TOKEN}"),
        Some(r##"{"title":"First Updated","body":"# Updated\n\n- new","source_url":"https://example.org/2","tags":["a","c"]}"##),
    )
    .await;
    assert_eq!(put.status, 204, "body={}", put.body);

    let single = request(
        port,
        "GET",
        &format!("/notes/{first_id}?token={TOKEN}"),
        None,
    )
    .await;
    let value: serde_json::Value = serde_json::from_str(&single.body).unwrap();
    assert_eq!(value["title"], "First Updated");
    assert!(
        value["body"].as_str().unwrap().contains("Updated"),
        "{value}"
    );
    assert_eq!(value["source_url"], "https://example.org/2");
    assert_eq!(value["tags"], serde_json::json!(["a", "c"]));

    let delete = request(
        port,
        "DELETE",
        &format!("/notes/{first_id}?token={TOKEN}"),
        None,
    )
    .await;
    assert_eq!(delete.status, 204);
    let missing = request(
        port,
        "GET",
        &format!("/notes/{first_id}?token={TOKEN}"),
        None,
    )
    .await;
    assert_eq!(missing.status, 404);
    assert_eq!(server.sink.len(), 1);

    server.stop().await;
}

#[tokio::test]
async fn folders_tags_and_unknown_paths() {
    let server = TestServer::start().await;
    let port = server.handle.port;
    let created = request(
        port,
        "POST",
        &format!("/notes?token={TOKEN}"),
        Some(r#"{"title":"Tagged","body":"x","tags":["rust","设计","rust"]}"#),
    )
    .await;
    assert_eq!(created.status, 201);

    let folders = request(port, "GET", &format!("/folders?token={TOKEN}"), None).await;
    assert_eq!(folders.status, 200);
    let value: serde_json::Value = serde_json::from_str(&folders.body).unwrap();
    assert_eq!(value["items"], serde_json::json!([]));
    assert_eq!(value["has_more"], false);

    let tags = request(port, "GET", &format!("/tags?token={TOKEN}"), None).await;
    assert_eq!(tags.status, 200);
    let value: serde_json::Value = serde_json::from_str(&tags.body).unwrap();
    assert_eq!(
        value["items"],
        serde_json::json!([
            {"id": "rust", "title": "rust"},
            {"id": "设计", "title": "设计"}
        ])
    );

    let unknown = request(port, "GET", &format!("/resources?token={TOKEN}"), None).await;
    assert_eq!(unknown.status, 404);
    let bad_method = request(port, "POST", &format!("/folders?token={TOKEN}"), Some("{}")).await;
    assert_eq!(bad_method.status, 405);

    server.stop().await;
}

#[tokio::test]
async fn invalid_json_and_oversized_body_return_expected_errors() {
    let server = TestServer::start().await;
    let port = server.handle.port;

    let invalid = request(
        port,
        "POST",
        &format!("/notes?token={TOKEN}"),
        Some("{not-json"),
    )
    .await;
    assert_eq!(invalid.status, 400, "body={}", invalid.body);
    assert!(invalid.body.contains("error"));

    // Content-Length 超过 10 MiB：服务端不读取正文直接返回 413。
    let raw = format!(
        "POST /notes?token={TOKEN} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 10485761\r\n\r\n"
    );
    let oversized = raw_request(port, raw.as_bytes()).await;
    assert_eq!(oversized.status, 413, "body={}", oversized.body);

    server.stop().await;
}

#[tokio::test]
async fn web_clipper_extension_auth_handshake_and_body_html_payload() {
    let server = TestServer::start().await;
    let port = server.handle.port;

    // 扩展首次打开：无已保存 token → GET /auth/check?token=undefined 必须 200 且 valid=false
    let check = request(port, "GET", "/auth/check?token=undefined", None).await;
    assert_eq!(check.status, 200, "body={}", check.body);
    let value: serde_json::Value = serde_json::from_str(&check.body).unwrap();
    assert_eq!(value["valid"], false);

    // 扩展请求授权：POST /auth?token=null（无有效 token）
    let auth = request(port, "POST", "/auth?token=null", Some("")).await;
    assert_eq!(auth.status, 200, "body={}", auth.body);
    let value: serde_json::Value = serde_json::from_str(&auth.body).unwrap();
    let auth_token = value["auth_token"]
        .as_str()
        .expect("应返回 auth_token")
        .to_owned();

    // 扩展轮询 auth_token（同时带 token=null）→ accepted + 配置 token
    let accepted = request(
        port,
        "GET",
        &format!("/auth/check?auth_token={auth_token}&token=null"),
        None,
    )
    .await;
    assert_eq!(accepted.status, 200, "body={}", accepted.body);
    let value: serde_json::Value = serde_json::from_str(&accepted.body).unwrap();
    assert_eq!(value["status"], "accepted");
    assert_eq!(value["token"], TOKEN);

    // 扩展之后用 token 验证
    let valid = request(port, "GET", &format!("/auth/check?token={TOKEN}"), None).await;
    assert_eq!(valid.status, 200);
    let value: serde_json::Value = serde_json::from_str(&valid.body).unwrap();
    assert_eq!(value["valid"], true);

    let wrong = request(port, "GET", "/auth/check?token=wrong", None).await;
    assert_eq!(wrong.status, 200);
    let value: serde_json::Value = serde_json::from_str(&wrong.body).unwrap();
    assert_eq!(value["valid"], false);

    // 扩展实际 POST 载荷：body_html + 逗号分隔 tags + parent_id/base_url/convert_to
    let created = request(
        port,
        "POST",
        &format!("/notes?nounce=123456&token={TOKEN}"),
        Some(
            r##"{"title":"Ext Page","body_html":"<div><h1>Ext Title</h1><p>Hi <b>bold</b></p><script>alert(1)</script></div>","base_url":"https://example.com","source_url":"https://example.com/page","parent_id":null,"tags":"tag1,tag2","convert_to":"markdown"}"##,
        ),
    )
    .await;
    assert_eq!(created.status, 201, "body={}", created.body);
    let value: serde_json::Value = serde_json::from_str(&created.body).unwrap();
    let id = value["id"].as_str().unwrap().to_owned();
    let single = request(port, "GET", &format!("/notes/{id}?token={TOKEN}"), None).await;
    assert_eq!(single.status, 200, "body={}", single.body);
    let note: serde_json::Value = serde_json::from_str(&single.body).unwrap();
    assert_eq!(note["title"], "Ext Page");
    assert_eq!(note["source_url"], "https://example.com/page");
    assert_eq!(note["tags"], serde_json::json!(["tag1", "tag2"]));
    let body = note["body"].as_str().unwrap();
    assert!(
        body.contains("Ext Title") && body.contains("bold"),
        "body={body}"
    );
    assert!(!body.contains("alert"), "脚本应清洗: {body}");
    server.stop().await;
}

#[tokio::test]
async fn folders_list_and_parent_id_routes_to_notebook() {
    let server = TestServer::start().await;
    let port = server.handle.port;
    server.sink.set_folders(vec![
        ClipFolder {
            id: UNFILED_FOLDER_ID.to_owned(),
            title: "未分类".to_owned(),
            parent_id: None,
        },
        ClipFolder {
            id: "Work".to_owned(),
            title: "Work".to_owned(),
            parent_id: None,
        },
    ]);

    let folders = request(
        port,
        "GET",
        &format!("/folders?as_tree=1&token={TOKEN}"),
        None,
    )
    .await;
    assert_eq!(folders.status, 200, "body={}", folders.body);
    let value: serde_json::Value = serde_json::from_str(&folders.body).unwrap();
    assert_eq!(
        value["items"],
        serde_json::json!([
            {"id": UNFILED_FOLDER_ID, "title": "未分类", "parent_id": ""},
            {"id": "Work", "title": "Work", "parent_id": ""}
        ])
    );
    assert_eq!(value["has_more"], false);

    let created = request(
        port,
        "POST",
        &format!("/notes?token={TOKEN}"),
        Some(r#"{"title":"In Work","body_html":"<p>hi</p>","parent_id":"Work","tags":""}"#),
    )
    .await;
    assert_eq!(created.status, 201, "body={}", created.body);
    let value: serde_json::Value = serde_json::from_str(&created.body).unwrap();
    let id = karst_core::NoteId::parse(value["id"].as_str().unwrap()).unwrap();
    let record = server.sink.load_clip(&id).unwrap().unwrap();
    assert_eq!(record.parent_id.as_deref(), Some("Work"));

    let root = request(
        port,
        "POST",
        &format!("/notes?token={TOKEN}"),
        Some(&format!(
            r#"{{"title":"Root note","body":"root","parent_id":"{UNFILED_FOLDER_ID}"}}"#
        )),
    )
    .await;
    assert_eq!(root.status, 201, "body={}", root.body);
    let value: serde_json::Value = serde_json::from_str(&root.body).unwrap();
    let root_id = karst_core::NoteId::parse(value["id"].as_str().unwrap()).unwrap();
    assert_eq!(
        server.sink.load_clip(&root_id).unwrap().unwrap().parent_id,
        None
    );
    server.stop().await;
}

#[tokio::test]
async fn extension_clip_localizes_inline_image_and_keeps_blocked_remote() {
    const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA==";
    let server = TestServer::start().await;
    let port = server.handle.port;
    let payload = format!(
        r##"{{"title":"Image Clip","body_html":"<p><img src=\"data:image/png;base64,{PNG_B64}\" alt=\"Inline\"><img src=\"http://127.0.0.1:9/blocked.png\" alt=\"Blocked\"></p>","source_url":"https://example.com/page","base_url":"https://example.com/page","tags":""}}"##
    );
    let created = request(
        port,
        "POST",
        &format!("/notes?token={TOKEN}"),
        Some(&payload),
    )
    .await;
    assert_eq!(created.status, 201, "body={}", created.body);
    let value: serde_json::Value = serde_json::from_str(&created.body).unwrap();
    let id = value["id"].as_str().unwrap().to_owned();
    let single = request(port, "GET", &format!("/notes/{id}?token={TOKEN}"), None).await;
    assert_eq!(single.status, 200, "body={}", single.body);
    let note: serde_json::Value = serde_json::from_str(&single.body).unwrap();
    let body = note["body"].as_str().unwrap();
    assert!(body.contains("attachments/mock-1.png"), "body={body}");
    assert!(
        body.contains("http://127.0.0.1:9/blocked.png"),
        "blocked remote URL should stay remote: {body}"
    );
    assert_eq!(server.sink.images().len(), 1);
    server.stop().await;
}

#[tokio::test]
async fn extension_screenshot_image_data_url_is_stored_as_attachment() {
    const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA==";
    let server = TestServer::start().await;
    let port = server.handle.port;
    let payload = format!(
        r##"{{"title":"Shot","image_data_url":"data:image/png;base64,{PNG_B64}","source_url":"https://example.com/page","tags":"shot","parent_id":null}}"##
    );
    let created = request(
        port,
        "POST",
        &format!("/notes?token={TOKEN}"),
        Some(&payload),
    )
    .await;
    assert_eq!(created.status, 201, "body={}", created.body);
    let value: serde_json::Value = serde_json::from_str(&created.body).unwrap();
    let id = value["id"].as_str().unwrap().to_owned();
    let single = request(port, "GET", &format!("/notes/{id}?token={TOKEN}"), None).await;
    assert_eq!(single.status, 200, "body={}", single.body);
    let note: serde_json::Value = serde_json::from_str(&single.body).unwrap();
    assert_eq!(note["title"], "Shot");
    let body = note["body"].as_str().unwrap();
    assert!(
        body.contains("![Screenshot](attachments/mock-1.png)"),
        "body={body}"
    );
    assert_eq!(server.sink.images().len(), 1);

    // 空正文 + 非法 data URL → 400，不创建空笔记
    let bad = request(
        port,
        "POST",
        &format!("/notes?token={TOKEN}"),
        Some(r#"{"title":"Bad","image_data_url":"data:image/svg+xml;base64,PHN2Zz4="}"#),
    )
    .await;
    assert_eq!(bad.status, 400, "body={}", bad.body);
    server.stop().await;
}
