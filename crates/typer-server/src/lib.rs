//! The typer server: the JSON document API (DESIGN.md §5, "Server API") and the UI bundle.
//!
//! | Method   | Path                   | Purpose                                                    |
//! |----------|------------------------|------------------------------------------------------------|
//! | `GET`    | `/api/docs`            | List documents                                             |
//! | `POST`   | `/api/docs`            | Create a document, `{"id", "content"?}`                    |
//! | `GET`    | `/api/docs/{id}`       | Native text and version; `If-None-Match` → 304             |
//! | `PUT`    | `/api/docs/{id}`       | Save `{"content"}`; needs `If-Match` and `Typer-Lease`     |
//! | `POST`   | `/api/docs/{id}/lease` | Claim or renew the lease to write, `{"lease"?, "take_over"?}` |
//! | `DELETE` | `/api/docs/{id}/lease` | Give the lease up (`Typer-Lease`)                          |
//!
//! Versions are sent as strong `ETag`s. Reading never needs a lease: any number of tabs can
//! view a document (and poll it with `If-None-Match`) while one holds the lease and writes.
//! Errors are JSON, `{"error": code, "message": text}`, plus `"version"` on a conflict.

use std::{
    convert::Infallible,
    path::Path,
    sync::Arc,
    time::{Instant, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequestParts, Path as UrlPath, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tower_http::services::{ServeDir, ServeFile};
use typer_core::{Document, format};
use typer_store::{DocId, DocumentStore, LeaseToken, Leases, StoreError, UserId, Version};

/// One mebibyte: about 175,000 words of English prose, at some 6 bytes a word with its space.
const MIB: usize = 1 << 20;

/// The largest request body accepted, about 11 million words. Axum's default of 2 MiB is only
/// some 350,000.
pub const MAX_BODY: usize = 64 * MIB;

/// The header that carries a lease token.
pub const LEASE_HEADER: HeaderName = HeaderName::from_static("typer-lease");

#[derive(Clone)]
struct AppState {
    store: Arc<dyn DocumentStore>,
    leases: Arc<Leases>,
}

/// The app: the API under `/api`, and the UI bundle in `ui_dir` (as built by `trunk build`).
/// The UI's own routes, `/d/{id}` (writing) and `/v/{id}` (viewing), serve its `index.html`.
pub fn app(store: Arc<dyn DocumentStore>, leases: Arc<Leases>, ui_dir: &Path) -> Router {
    let api = Router::new()
        .route("/docs", get(list).post(create))
        .route("/docs/{id}", get(load).put(save))
        .route("/docs/{id}/lease", post(claim_lease).delete(release_lease))
        .fallback(|| async { ApiError::NotFound("no such endpoint") })
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(AppState { store, leases });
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

/// The document named by the `{id}` path segment. Taking it as a `DocId` rather than a string
/// means no route can skip the name check, which is what keeps paths inside the user's folder.
struct DocPath(DocId);

impl<S: Send + Sync> FromRequestParts<S> for DocPath {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<DocPath, Response> {
        let UrlPath(id) = UrlPath::<String>::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        doc_id(id).map(DocPath).map_err(IntoResponse::into_response)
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
    /// Native-format text; an empty document if absent. A conflict copy is created with the
    /// text that couldn't be saved.
    content: Option<String>,
}

#[derive(Deserialize)]
struct SaveRequest {
    content: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LeaseRequest {
    /// The token the caller already has, to renew the lease or claim it back.
    lease: Option<String>,
    /// Take the lease even from a live holder.
    take_over: bool,
}

async fn list(State(state): State<AppState>, User(user): User) -> Result<Response, ApiError> {
    let docs = blocking(move || state.store.list(&user)).await?;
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
    State(state): State<AppState>,
    User(user): User,
    Json(request): Json<CreateRequest>,
) -> Result<Response, ApiError> {
    let id = doc_id(request.id)?;
    let doc = match request.content {
        Some(content) => parse(&content)?,
        None => Document::default(),
    };
    let version = {
        let id = id.clone();
        blocking(move || state.store.create(&user, &id, &doc)).await?
    };
    let body = json!({ "id": id.as_str(), "version": version.as_str() });
    Ok((StatusCode::CREATED, etag(&version), Json(body)).into_response())
}

async fn load(
    State(state): State<AppState>,
    User(user): User,
    DocPath(id): DocPath,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let loaded = {
        let id = id.clone();
        blocking(move || state.store.load(&user, &id)).await?
    };
    if none_match(&headers, &loaded.version) {
        return Ok((StatusCode::NOT_MODIFIED, etag(&loaded.version)).into_response());
    }
    // A struct of borrows, unlike `json!`, serializes the text without copying it first.
    #[derive(Serialize)]
    struct Body<'a> {
        id: &'a str,
        content: &'a str,
        version: &'a str,
    }
    let body = Body {
        id: id.as_str(),
        content: &loaded.text,
        version: loaded.version.as_str(),
    };
    Ok((etag(&loaded.version), Json(body)).into_response())
}

/// Saves. The lease says this caller may write; the version, compared by the store under its
/// lock, says nothing was written since this caller's last save. A save renews the lease.
async fn save(
    State(state): State<AppState>,
    User(user): User,
    DocPath(id): DocPath,
    headers: HeaderMap,
    Json(request): Json<SaveRequest>,
) -> Result<Response, ApiError> {
    let expected = if_match(&headers)?;
    let lease = lease_header(&headers)?;
    let doc = parse(&request.content)?;
    state
        .leases
        .claim(&user, &id, Some(lease), false, Instant::now())
        .map_err(|_| ApiError::LeaseLost)?;
    let version = blocking(move || state.store.save(&user, &id, &doc, &expected)).await?;
    let body = json!({ "version": version.as_str() });
    Ok((etag(&version), Json(body)).into_response())
}

/// Claims or renews the lease, returning it with the document's current version, so a holder
/// coming back online can tell whether anything was saved while it was away.
async fn claim_lease(
    State(state): State<AppState>,
    User(user): User,
    DocPath(id): DocPath,
    request: Option<Json<LeaseRequest>>,
) -> Result<Response, ApiError> {
    let request = request.map(|Json(r)| r).unwrap_or_default();
    let token = request
        .lease
        .map(|t| LeaseToken::parse(&t).ok_or(ApiError::BadLease))
        .transpose()?;
    let loaded = {
        let (store, user, id) = (Arc::clone(&state.store), user.clone(), id.clone());
        blocking(move || store.load(&user, &id)).await?
    };
    let lease = state
        .leases
        .claim(&user, &id, token, request.take_over, Instant::now())
        .map_err(|_| ApiError::Leased)?;
    let body = json!({ "lease": lease.as_str(), "version": loaded.version.as_str() });
    Ok((etag(&loaded.version), Json(body)).into_response())
}

async fn release_lease(
    State(state): State<AppState>,
    User(user): User,
    DocPath(id): DocPath,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let lease = lease_header(&headers)?;
    state.leases.release(&user, &id, &lease);
    Ok(StatusCode::NO_CONTENT.into_response())
}

fn doc_id(id: String) -> Result<DocId, ApiError> {
    DocId::new(id).map_err(|error| ApiError::InvalidId(error.to_string()))
}

fn parse(content: &str) -> Result<Document, ApiError> {
    format::parse(content).map_err(|error| ApiError::InvalidDocument(error.to_string()))
}

fn lease_header(headers: &HeaderMap) -> Result<LeaseToken, ApiError> {
    let value = headers.get(LEASE_HEADER).ok_or(ApiError::LeaseRequired)?;
    value
        .to_str()
        .ok()
        .and_then(|v| LeaseToken::parse(v.trim()))
        .ok_or(ApiError::BadLease)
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

fn etag(version: &Version) -> [(HeaderName, HeaderValue); 1] {
    let value = HeaderValue::from_str(&format!("\"{version}\""))
        .expect("a version is hex, so it is a valid header value");
    [(header::ETAG, value)]
}

/// An entity tag without its quotes (if it has them).
fn unquote(tag: &str) -> &str {
    tag.strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(tag)
}

/// The version a save is based on, from `If-Match`. Only a single version is accepted: a list
/// or `*` would let a save go through without naming what it replaces.
fn if_match(headers: &HeaderMap) -> Result<Version, ApiError> {
    let value = headers
        .get(header::IF_MATCH)
        .ok_or(ApiError::PreconditionRequired)?;
    let value = value.to_str().map_err(|_| ApiError::BadVersion)?.trim();
    Version::parse(unquote(value)).ok_or(ApiError::BadVersion)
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
        let tag = unquote(tag.strip_prefix("W/").unwrap_or(tag));
        tag == "*" || tag == current.as_str()
    })
}

enum ApiError {
    InvalidId(String),
    NotFound(&'static str),
    /// A store call failed; its message is the store's own.
    Store(StoreError),
    PreconditionRequired,
    BadVersion,
    InvalidDocument(String),
    /// Someone else is writing the document.
    Leased,
    /// The save's lease was taken over by someone else.
    LeaseLost,
    LeaseRequired,
    BadLease,
    Internal(String),
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> ApiError {
        ApiError::Store(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let internal = |message: &dyn std::fmt::Display| {
            eprintln!("typer: internal error: {message}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "internal error".to_owned(),
            )
        };
        let (status, code, message) = match &self {
            ApiError::InvalidId(message) => {
                (StatusCode::BAD_REQUEST, "invalid_id", message.clone())
            }
            ApiError::NotFound(message) => (StatusCode::NOT_FOUND, "not_found", (*message).into()),
            ApiError::Store(StoreError::Io(error)) => internal(error),
            ApiError::Store(error) => {
                let (status, code) = match error {
                    StoreError::NotFound => (StatusCode::NOT_FOUND, "not_found"),
                    StoreError::AlreadyExists => (StatusCode::CONFLICT, "already_exists"),
                    StoreError::Conflict { .. } => (StatusCode::CONFLICT, "conflict"),
                    StoreError::NotText => (StatusCode::UNPROCESSABLE_ENTITY, "not_text"),
                    StoreError::Io(_) => unreachable!("handled above"),
                };
                (status, code, error.to_string())
            }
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
            ApiError::Leased => (
                StatusCode::CONFLICT,
                "leased",
                "the document is being written elsewhere".into(),
            ),
            ApiError::LeaseLost => (
                StatusCode::CONFLICT,
                "lease_lost",
                "the document is now being written elsewhere".into(),
            ),
            ApiError::LeaseRequired => (
                StatusCode::PRECONDITION_REQUIRED,
                "lease_required",
                "a save needs the Typer-Lease header".into(),
            ),
            ApiError::BadLease => (
                StatusCode::BAD_REQUEST,
                "bad_lease",
                "not a lease token".into(),
            ),
            ApiError::Internal(message) => internal(message),
        };
        let mut body = json!({ "error": code, "message": message });
        if let ApiError::Store(StoreError::Conflict { current }) = &self {
            body["version"] = current.as_str().into();
            return (status, etag(current), Json(body)).into_response();
        }
        (status, Json(body)).into_response()
    }
}
