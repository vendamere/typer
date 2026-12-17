//! The JSON API, driven through the router with `oneshot`.

use std::{fs, path::PathBuf, sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use typer_server::LEASE_HEADER;
use typer_store::{FsStore, Leases};

/// The lease token of the tab most tests write from.
const TAB: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Another tab.
const OTHER_TAB: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

struct Server {
    dir: tempfile::TempDir,
    app: Router,
}

impl Server {
    fn new() -> Server {
        Server::with_lease_ttl(typer_store::LEASE_TTL)
    }

    fn with_lease_ttl(ttl: Duration) -> Server {
        let dir = tempfile::tempdir().unwrap();
        let ui = dir.path().join("ui");
        fs::create_dir(&ui).unwrap();
        fs::write(ui.join("index.html"), "<!doctype html><title>typer</title>").unwrap();
        fs::write(ui.join("app.js"), "// app").unwrap();
        let store = FsStore::new(dir.path().join("data"));
        let app = typer_server::app(Arc::new(store), Arc::new(Leases::new(ttl)), &ui);
        Server { dir, app }
    }

    fn file(&self, id: &str) -> PathBuf {
        self.dir.path().join(format!("data/default/{id}.typer"))
    }

    async fn send(&self, request: Request<Body>) -> Response {
        self.app.clone().oneshot(request).await.unwrap()
    }

    async fn get(&self, uri: &str) -> Response {
        self.send(Request::get(uri).body(Body::empty()).unwrap())
            .await
    }

    async fn create(&self, id: &str) -> Response {
        self.send(json_request(Method::POST, "/api/docs", json!({ "id": id })))
            .await
    }

    async fn put(&self, id: &str, if_match: Option<&str>, content: &str) -> Response {
        self.put_as(Some(TAB), id, if_match, content).await
    }

    async fn put_as(
        &self,
        lease: Option<&str>,
        id: &str,
        if_match: Option<&str>,
        content: &str,
    ) -> Response {
        let mut request = json_request(
            Method::PUT,
            &format!("/api/docs/{id}"),
            json!({ "content": content }),
        );
        if let Some(version) = if_match {
            request
                .headers_mut()
                .insert(header::IF_MATCH, version.parse().unwrap());
        }
        if let Some(lease) = lease {
            request
                .headers_mut()
                .insert(LEASE_HEADER, lease.parse().unwrap());
        }
        self.send(request).await
    }

    /// Creates a document and returns its ETag.
    async fn created(&self, id: &str) -> String {
        let response = self.create(id).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        etag(&response)
    }
}

fn json_request(method: Method, uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn etag(response: &Response) -> String {
    response.headers()[header::ETAG]
        .to_str()
        .unwrap()
        .to_owned()
}

async fn body(response: Response) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

async fn json(response: Response) -> Value {
    serde_json::from_slice(&body(response).await).unwrap()
}

#[tokio::test]
async fn a_new_server_lists_no_documents() {
    let server = Server::new();
    let response = server.get("/api/docs").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json(response).await, json!([]));
}

#[tokio::test]
async fn a_created_document_is_listed_and_fetched() {
    let server = Server::new();
    let response = server.create("Chapter 1").await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let tag = etag(&response);
    let created = json(response).await;
    assert_eq!(created["id"], "Chapter 1");
    assert_eq!(tag, format!("\"{}\"", created["version"].as_str().unwrap()));

    let list = json(server.get("/api/docs").await).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], "Chapter 1");
    assert!(list[0]["modified"].as_u64().unwrap() > 0);

    let response = server.get("/api/docs/Chapter%201").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(etag(&response), tag);
    let doc = json(response).await;
    assert_eq!(doc["id"], "Chapter 1");
    assert_eq!(doc["content"], "typer 1\n");
    assert_eq!(doc["version"], created["version"]);
    assert!(server.file("Chapter 1").exists());
}

#[tokio::test]
async fn creating_an_existing_document_is_refused() {
    let server = Server::new();
    server.created("draft").await;
    let response = server.create("draft").await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json(response).await["error"], "already_exists");
}

#[tokio::test]
async fn names_that_could_escape_the_data_directory_are_refused() {
    let server = Server::new();
    for id in ["../escape", ".hidden", "a/b", ""] {
        let response = server.create(id).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{id:?}");
        assert_eq!(json(response).await["error"], "invalid_id");
    }
    let response = server.get("/api/docs/..%2Fescape").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_missing_document_is_not_found() {
    let server = Server::new();
    let response = server.get("/api/docs/nope").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(json(response).await["error"], "not_found");
    let version = "0".repeat(64);
    let response = server.put("nope", Some(&version), "typer 1\n").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_save_from_the_current_version_is_stored() {
    let server = Server::new();
    let v1 = server.created("draft").await;
    let response = server
        .put("draft", Some(&v1), "typer 1\nHello *there*\n")
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let v2 = etag(&response);
    assert_ne!(v1, v2);
    assert_eq!(
        v2,
        format!("\"{}\"", json(response).await["version"].as_str().unwrap())
    );

    let doc = json(server.get("/api/docs/draft").await).await;
    assert_eq!(doc["content"], "typer 1\nHello *there*\n");
    assert_eq!(
        fs::read_to_string(server.file("draft")).unwrap(),
        "typer 1\nHello *there*\n"
    );
}

#[tokio::test]
async fn an_unquoted_version_is_accepted() {
    let server = Server::new();
    let v1 = server.created("draft").await;
    let response = server
        .put("draft", Some(v1.trim_matches('"')), "typer 1\nx\n")
        .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_save_from_an_old_version_is_a_conflict() {
    let server = Server::new();
    let v1 = server.created("draft").await;
    let v2 = etag(&server.put("draft", Some(&v1), "typer 1\nfirst\n").await);

    let response = server.put("draft", Some(&v1), "typer 1\nsecond\n").await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(etag(&response), v2);
    let error = json(response).await;
    assert_eq!(error["error"], "conflict");
    assert_eq!(format!("\"{}\"", error["version"].as_str().unwrap()), v2);
    assert_eq!(
        fs::read_to_string(server.file("draft")).unwrap(),
        "typer 1\nfirst\n"
    );
}

#[tokio::test]
async fn a_change_made_in_another_editor_is_a_conflict() {
    let server = Server::new();
    let v1 = server.created("draft").await;
    fs::write(server.file("draft"), "typer 1\nedited elsewhere\n").unwrap();

    let response = server.put("draft", Some(&v1), "typer 1\nmine\n").await;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    // Reloading gets the other editor's text and a version that saves.
    let response = server.get("/api/docs/draft").await;
    let v2 = etag(&response);
    assert_eq!(
        json(response).await["content"],
        "typer 1\nedited elsewhere\n"
    );
    let response = server.put("draft", Some(&v2), "typer 1\nmine\n").await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_save_must_name_a_single_version() {
    let server = Server::new();
    let v1 = server.created("draft").await;

    let response = server.put("draft", None, "typer 1\nx\n").await;
    assert_eq!(response.status(), StatusCode::PRECONDITION_REQUIRED);
    assert_eq!(json(response).await["error"], "precondition_required");

    for bad in ["*", "\"abc\"", &format!("{v1}, {v1}")] {
        let response = server.put("draft", Some(bad), "typer 1\nx\n").await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad:?}");
        assert_eq!(json(response).await["error"], "bad_version");
    }
}

#[tokio::test]
async fn a_document_that_does_not_parse_is_not_saved() {
    let server = Server::new();
    let v1 = server.created("draft").await;
    let response = server.put("draft", Some(&v1), "# Markdown\n").await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(json(response).await["error"], "invalid_document");
    assert_eq!(
        fs::read_to_string(server.file("draft")).unwrap(),
        "typer 1\n"
    );
}

#[tokio::test]
async fn a_file_that_does_not_parse_is_still_listed_and_fetched() {
    let server = Server::new();
    server.created("draft").await;
    fs::write(server.file("draft"), "# Markdown\n").unwrap();
    assert_eq!(json(server.get("/api/docs").await).await[0]["id"], "draft");
    let response = server.get("/api/docs/draft").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json(response).await["content"], "# Markdown\n");
}

#[tokio::test]
async fn a_file_that_is_not_utf8_is_reported() {
    let server = Server::new();
    server.created("draft").await;
    fs::write(server.file("draft"), b"typer 1\n\xff\n").unwrap();
    let response = server.get("/api/docs/draft").await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(json(response).await["error"], "not_text");
}

#[tokio::test]
async fn an_unchanged_document_is_not_sent_again() {
    let server = Server::new();
    let v1 = server.created("draft").await;
    let request = |tag: &str| {
        Request::get("/api/docs/draft")
            .header(header::IF_NONE_MATCH, tag)
            .body(Body::empty())
            .unwrap()
    };

    let response = server.send(request(&v1)).await;
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(etag(&response), v1);
    assert!(body(response).await.is_empty());

    let v2 = etag(&server.put("draft", Some(&v1), "typer 1\nchanged\n").await);
    let response = server.send(request(&v1)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(etag(&response), v2);
    let response = server.send(request(&format!("W/{v1}, {v2}"))).await;
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn a_document_larger_than_axums_default_limit_saves() {
    let server = Server::new();
    let v1 = server.created("novel").await;
    let paragraph = "All work and no play makes Jack a dull boy. ".repeat(20);
    let content = format!("typer 1\n{}", format!("{paragraph}\n").repeat(5000));
    assert!(content.len() > 4 * 1024 * 1024);
    let response = server.put("novel", Some(&v1), &content).await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_ui_is_served_for_its_routes() {
    let server = Server::new();
    for uri in ["/", "/d/draft", "/v/Chapter%201"] {
        let response = server.get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert!(
            String::from_utf8(body(response).await)
                .unwrap()
                .contains("<title>typer")
        );
    }
    let response = server.get("/app.js").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        server.get("/missing.js").await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn unknown_api_paths_are_json_errors() {
    let server = Server::new();
    let response = server.get("/api/nope").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(json(response).await["error"], "not_found");
}

impl Server {
    async fn claim(&self, id: &str, body: Value) -> Response {
        self.send(json_request(
            Method::POST,
            &format!("/api/docs/{id}/lease"),
            body,
        ))
        .await
    }

    async fn release(&self, id: &str, lease: &str) -> Response {
        self.send(
            Request::delete(format!("/api/docs/{id}/lease"))
                .header(LEASE_HEADER, lease)
                .body(Body::empty())
                .unwrap(),
        )
        .await
    }
}

#[tokio::test]
async fn a_claimed_lease_comes_with_the_current_version() {
    let server = Server::new();
    let v1 = server.created("draft").await;
    let response = server
        .send(
            Request::post("/api/docs/draft/lease")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK, "no body is needed");
    assert_eq!(etag(&response), v1);
    let lease = json(response).await;
    assert_eq!(lease["lease"].as_str().unwrap().len(), 32);
    assert_eq!(format!("\"{}\"", lease["version"].as_str().unwrap()), v1);

    let response = server.claim("nope", json!({})).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_second_tab_can_only_view_until_it_takes_over() {
    let server = Server::new();
    let v1 = server.created("draft").await;
    let response = server.claim("draft", json!({ "lease": TAB })).await;
    assert_eq!(json(response).await["lease"], TAB);

    // The other tab is refused the lease, can't save, and can still read.
    let response = server.claim("draft", json!({})).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json(response).await["error"], "leased");
    let response = server
        .put_as(Some(OTHER_TAB), "draft", Some(&v1), "typer 1\nstray key\n")
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json(response).await["error"], "lease_lost");
    assert_eq!(server.get("/api/docs/draft").await.status(), StatusCode::OK);
    let v2 = etag(&server.put("draft", Some(&v1), "typer 1\nmine\n").await);

    // Taking over moves the lease, and the first tab's next save is refused.
    let response = server
        .claim("draft", json!({ "lease": OTHER_TAB, "take_over": true }))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = server
        .put("draft", Some(&v2), "typer 1\nmine, more\n")
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json(response).await["error"], "lease_lost");
    assert_eq!(
        fs::read_to_string(server.file("draft")).unwrap(),
        "typer 1\nmine\n"
    );
    let response = server
        .put_as(Some(OTHER_TAB), "draft", Some(&v2), "typer 1\ntheirs\n")
        .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_save_needs_a_lease_token() {
    let server = Server::new();
    let v1 = server.created("draft").await;
    let response = server
        .put_as(None, "draft", Some(&v1), "typer 1\nx\n")
        .await;
    assert_eq!(response.status(), StatusCode::PRECONDITION_REQUIRED);
    assert_eq!(json(response).await["error"], "lease_required");
    let response = server
        .put_as(Some("not-a-token"), "draft", Some(&v1), "typer 1\nx\n")
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json(response).await["error"], "bad_lease");
    let response = server.claim("draft", json!({ "lease": "nope" })).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_released_lease_is_free_to_claim() {
    let server = Server::new();
    server.created("draft").await;
    server.claim("draft", json!({ "lease": TAB })).await;
    assert_eq!(
        server.release("draft", OTHER_TAB).await.status(),
        StatusCode::NO_CONTENT
    );
    let response = server.claim("draft", json!({})).await;
    assert_eq!(
        response.status(),
        StatusCode::CONFLICT,
        "only the holder releases"
    );
    server.release("draft", TAB).await;
    let response = server.claim("draft", json!({})).await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_holder_coming_back_carries_on_if_nobody_wrote() {
    let server = Server::with_lease_ttl(Duration::from_millis(1));
    let v1 = server.created("draft").await;
    server.claim("draft", json!({ "lease": TAB })).await;
    tokio::time::sleep(Duration::from_millis(10)).await;

    // The lease lapsed while the laptop slept, but nobody claimed it.
    let response = server.claim("draft", json!({ "lease": TAB })).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(etag(&response), v1, "nothing was saved meanwhile");
    let response = server
        .put("draft", Some(&v1), "typer 1\nwritten offline\n")
        .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_holder_coming_back_after_someone_wrote_saves_a_conflict_copy() {
    let server = Server::with_lease_ttl(Duration::from_millis(1));
    let v1 = server.created("draft").await;
    server.claim("draft", json!({ "lease": TAB })).await;
    tokio::time::sleep(Duration::from_millis(10)).await;

    // The laptop's lease lapsed; the phone claims it, writes, and lets it lapse too.
    let response = server.claim("draft", json!({ "lease": OTHER_TAB })).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "a lapsed lease can be claimed"
    );
    let response = server
        .put_as(
            Some(OTHER_TAB),
            "draft",
            Some(&v1),
            "typer 1\nfrom the phone\n",
        )
        .await;
    let v2 = etag(&response);
    tokio::time::sleep(Duration::from_millis(10)).await;

    // The laptop gets the lease back, sees a new version, and its save is refused...
    let response = server.claim("draft", json!({ "lease": TAB })).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(etag(&response), v2);
    let offline = "typer 1\nwritten offline\n";
    let response = server.put("draft", Some(&v1), offline).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json(response).await["error"], "conflict");

    // ...so it keeps its text as a copy, and both documents are listed.
    let copy = "draft (conflict 2026-12-16 14.03)";
    let response = server
        .send(json_request(
            Method::POST,
            "/api/docs",
            json!({ "id": copy, "content": offline }),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(fs::read_to_string(server.file(copy)).unwrap(), offline);
    assert_eq!(
        fs::read_to_string(server.file("draft")).unwrap(),
        "typer 1\nfrom the phone\n"
    );
    assert_eq!(
        json(server.get("/api/docs").await)
            .await
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn a_document_can_be_created_with_content() {
    let server = Server::new();
    let content = "typer 1\n    Title\n\nSome *bold* text.\n";
    let response = server
        .send(json_request(
            Method::POST,
            "/api/docs",
            json!({ "id": "draft", "content": content }),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let tag = etag(&response);
    let doc = json(server.get("/api/docs/draft").await).await;
    assert_eq!(doc["content"], content);
    assert_eq!(format!("\"{}\"", doc["version"].as_str().unwrap()), tag);

    let response = server
        .send(json_request(
            Method::POST,
            "/api/docs",
            json!({ "id": "broken", "content": "# Markdown\n" }),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!server.file("broken").exists());
}
