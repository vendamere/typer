//! The typer server: the JSON document API (DESIGN.md §5, "Server API") and the UI bundle.
//!
//! | Method | Path              | Purpose                                                      |
//! |--------|-------------------|--------------------------------------------------------------|
//! | `GET`  | `/api/docs`       | List documents                                               |
//! | `POST` | `/api/docs`       | Create an empty document, `{"id": name}`                     |
//! | `GET`  | `/api/docs/{id}`  | The document's native text and version; `If-None-Match` → 304 |
//! | `PUT`  | `/api/docs/{id}`  | Save `{"content": text}`; needs `If-Match`, 409 on conflict  |
//!
//! Versions are sent as strong `ETag`s. Fetching never locks anything: any number of tabs can
//! read a document (and poll it with `If-None-Match`) while one writes. Errors are JSON,
//! `{"error": code, "message": text}`, plus `"version"` on a conflict.

use std::{convert::Infallible, path::Path, sync::Arc, time::UNIX_EPOCH};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequestParts, Path as UrlPath, State},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tower_http::services::{ServeDir, ServeFile};
use typer_core::{Document, format};
use typer_store::{DocId, DocumentStore, StoreError, UserId, Version};

/// The largest request body accepted. Axum's default of 2 MB is only some 350,000 words.
pub const MAX_BODY: usize = 64 * 1024 * 1024;

type Store = Arc<dyn DocumentStore>;

/// The app: the API under `/api`, and the UI bundle in `ui_dir` (as built by `trunk build`).
/// The UI's own routes, `/d/{id}` (writing) and `/v/{id}` (viewing), serve its `index.html`.
pub fn app(store: Store, ui_dir: &Path) -> Router {
    let api = Router::new()
        .route("/docs", get(list).post(create))
        .route("/docs/{id}", get(load).put(save))
        .fallback(|| async { ApiError::NotFound("no such endpoint") })
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(store);
    let index = ui_dir.join("index.html");
    Router::new()
        .nest("/api", api)
        .route_service("/d/{id}", ServeFile::new(&index))
        .route_service("/v/{id}", ServeFile::new(&index))
        .fallback_service(ServeDir::new(ui_dir))
}

/// The signed-in user. There are no accounts yet, so it is always the default user.
pub struct User(pub UserId);

impl<S: Send + Sync> FromRequestParts<S> for User {
    type Rejection = Infallible;

    async fn from_request_parts(_parts: &mut Parts, _state: &S) -> Result<User, Infallible> {
        Ok(User(UserId::default_user()))
    }
}

#[derive(Serialize)]
struct DocEntry {
    id: String,
    /// Milliseconds since the Unix epoch.
    modified: u64,
}

#[derive(Deserialize)]
struct CreateRequest {
    id: String,
}

#[derive(Deserialize)]
struct SaveRequest {
    content: String,
}

async fn list(State(store): State<Store>, User(user): User) -> Result<Response, ApiError> {
    let docs = blocking(move || store.list(&user)).await?;
    let entries: Vec<DocEntry> = docs
        .into_iter()
        .map(|doc| DocEntry {
            id: doc.id.to_string(),
            modified: doc
                .modified
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
        })
        .collect();
    Ok(Json(entries).into_response())
}

async fn create(
    State(store): State<Store>,
    User(user): User,
    Json(request): Json<CreateRequest>,
) -> Result<Response, ApiError> {
    let id = doc_id(request.id)?;
    let version = {
        let id = id.clone();
        blocking(move || store.create(&user, &id, &Document::default())).await?
    };
    let body = json!({ "id": id.as_str(), "version": version.as_str() });
    Ok((StatusCode::CREATED, etag(&version), Json(body)).into_response())
}

async fn load(
    State(store): State<Store>,
    User(user): User,
    UrlPath(id): UrlPath<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let id = doc_id(id)?;
    let loaded = {
        let id = id.clone();
        blocking(move || store.load(&user, &id)).await?
    };
    if none_match(&headers, &loaded.version) {
        return Ok((StatusCode::NOT_MODIFIED, etag(&loaded.version)).into_response());
    }
    let body = json!({
        "id": id.as_str(),
        "content": loaded.text,
        "version": loaded.version.as_str(),
    });
    Ok((etag(&loaded.version), Json(body)).into_response())
}

async fn save(
    State(store): State<Store>,
    User(user): User,
    UrlPath(id): UrlPath<String>,
    headers: HeaderMap,
    Json(request): Json<SaveRequest>,
) -> Result<Response, ApiError> {
    let id = doc_id(id)?;
    let expected = if_match(&headers)?;
    let doc = format::parse(&request.content)
        .map_err(|error| ApiError::InvalidDocument(error.to_string()))?;
    let version = blocking(move || store.save(&user, &id, &doc, &expected)).await?;
    let body = json!({ "version": version.as_str() });
    Ok((etag(&version), Json(body)).into_response())
}

fn doc_id(id: String) -> Result<DocId, ApiError> {
    DocId::new(id).map_err(|error| ApiError::InvalidId(error.to_string()))
}

/// Runs a store call on a blocking thread.
async fn blocking<T: Send + 'static>(
    call: impl FnOnce() -> Result<T, StoreError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(call)
        .await
        .map_err(|error| ApiError::Internal(error.to_string()))?
        .map_err(ApiError::from)
}

fn etag(version: &Version) -> [(header::HeaderName, HeaderValue); 1] {
    let value = HeaderValue::from_str(&format!("\"{version}\""))
        .expect("a version is hex, so it is a valid header value");
    [(header::ETAG, value)]
}

/// The version a save is based on, from `If-Match`. Only a single version is accepted: a list
/// or `*` would let a save go through without naming what it replaces.
fn if_match(headers: &HeaderMap) -> Result<Version, ApiError> {
    let value = headers
        .get(header::IF_MATCH)
        .ok_or(ApiError::PreconditionRequired)?;
    let value = value.to_str().map_err(|_| ApiError::BadVersion)?.trim();
    let tag = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    Version::parse(tag).ok_or(ApiError::BadVersion)
}

/// Whether `If-None-Match` lists `current` (or is `*`), so the client already has it.
fn none_match(headers: &HeaderMap, current: &Version) -> bool {
    let Some(value) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    value.split(',').map(str::trim).any(|tag| {
        let tag = tag.strip_prefix("W/").unwrap_or(tag);
        let tag = tag
            .strip_prefix('"')
            .and_then(|t| t.strip_suffix('"'))
            .unwrap_or(tag);
        tag == "*" || tag == current.as_str()
    })
}

enum ApiError {
    InvalidId(String),
    NotFound(&'static str),
    AlreadyExists,
    Conflict(Version),
    PreconditionRequired,
    BadVersion,
    InvalidDocument(String),
    NotText,
    Internal(String),
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> ApiError {
        match error {
            StoreError::NotFound => ApiError::NotFound("no such document"),
            StoreError::AlreadyExists => ApiError::AlreadyExists,
            StoreError::Conflict { current } => ApiError::Conflict(current),
            StoreError::NotText => ApiError::NotText,
            StoreError::Io(error) => ApiError::Internal(error.to_string()),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = match &self {
            ApiError::InvalidId(message) => {
                (StatusCode::BAD_REQUEST, "invalid_id", message.clone())
            }
            ApiError::NotFound(message) => (StatusCode::NOT_FOUND, "not_found", (*message).into()),
            ApiError::AlreadyExists => (
                StatusCode::CONFLICT,
                "already_exists",
                "a document with that name already exists".into(),
            ),
            ApiError::Conflict(_) => (
                StatusCode::CONFLICT,
                "conflict",
                "the document changed elsewhere".into(),
            ),
            ApiError::PreconditionRequired => (
                StatusCode::PRECONDITION_REQUIRED,
                "precondition_required",
                "a save needs If-Match with the version it is based on".into(),
            ),
            ApiError::BadVersion => (
                StatusCode::BAD_REQUEST,
                "bad_version",
                "If-Match must hold a single version".into(),
            ),
            ApiError::InvalidDocument(message) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_document",
                message.clone(),
            ),
            ApiError::NotText => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "not_text",
                "the file isn't UTF-8 text".into(),
            ),
            ApiError::Internal(message) => {
                eprintln!("typer: internal error: {message}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "internal error".into(),
                )
            }
        };
        let mut body = json!({ "error": code, "message": message });
        if let ApiError::Conflict(current) = &self {
            body["version"] = current.as_str().into();
            return (status, etag(current), Json(body)).into_response();
        }
        (status, Json(body)).into_response()
    }
}
