//! `HttpBackend`: the server's JSON API (DESIGN.md §5, "Server API"), through `fetch`.

use leptos::prelude::window;
use serde::Deserialize;
use serde_json::json;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Headers, Request, RequestCache, RequestInit, Response};

use crate::backend::{Backend, BackendError, Claimed, DocInfo, Loaded};
use crate::route::encode;

/// The header that carries a lease token.
const LEASE_HEADER: &str = "Typer-Lease";

/// Talks to the server the page was loaded from.
#[derive(Clone, Debug)]
pub struct HttpBackend {
    base: String,
}

impl Default for HttpBackend {
    fn default() -> HttpBackend {
        HttpBackend {
            base: "/api/docs".into(),
        }
    }
}

#[derive(Deserialize)]
struct DocEntry {
    id: String,
    modified: f64,
}

#[derive(Deserialize)]
struct DocBody {
    content: String,
    version: String,
}

#[derive(Deserialize)]
struct VersionBody {
    version: String,
}

#[derive(Deserialize)]
struct LeaseBody {
    lease: String,
    version: String,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: String,
    message: String,
}

struct Reply {
    status: u16,
    body: String,
}

impl HttpBackend {
    fn doc_url(&self, id: &str) -> String {
        format!("{}/{}", self.base, encode(id))
    }

    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<serde_json::Value>,
        keepalive: bool,
    ) -> Result<Request, BackendError> {
        let fail = |_| BackendError::Rejected("couldn't make the request".into());
        let init = RequestInit::new();
        init.set_method(method);
        // Every answer has to come from the server: a cached document could be an old version.
        init.set_cache(RequestCache::NoStore);
        if keepalive {
            // Not exposed by web-sys without its unstable APIs.
            let _ = js_sys::Reflect::set(&init, &JsValue::from_str("keepalive"), &JsValue::TRUE);
        }
        let all = Headers::new().map_err(fail)?;
        for (name, value) in headers {
            all.set(name, value).map_err(fail)?;
        }
        if let Some(body) = body {
            all.set("Content-Type", "application/json").map_err(fail)?;
            init.set_body(&JsValue::from_str(&body.to_string()));
        }
        init.set_headers(&all);
        Request::new_with_str_and_init(url, &init).map_err(fail)
    }

    async fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<serde_json::Value>,
    ) -> Result<Reply, BackendError> {
        let request = self.request(method, url, headers, body, false)?;
        // `fetch` only fails when there is no answer at all.
        let response: Response = JsFuture::from(window().fetch_with_request(&request))
            .await
            .map_err(|_| BackendError::Offline)?
            .unchecked_into();
        let status = response.status();
        let body = match response.text() {
            Ok(text) => JsFuture::from(text)
                .await
                .map_err(|_| BackendError::Offline)?
                .as_string()
                .unwrap_or_default(),
            Err(_) => String::new(),
        };
        match status {
            200..=299 | 304 => Ok(Reply { status, body }),
            // A proxy in front of a server that is down (`trunk serve`, say).
            502..=504 => Err(BackendError::Offline),
            _ => Err(error(status, &body)),
        }
    }
}

fn error(status: u16, body: &str) -> BackendError {
    let Ok(ErrorBody { error, message }) = serde_json::from_str(body) else {
        return BackendError::Rejected(format!("server error {status}"));
    };
    match error.as_str() {
        "not_found" => BackendError::NotFound,
        "invalid_id" => BackendError::InvalidName(message),
        "already_exists" => BackendError::AlreadyExists,
        "leased" => BackendError::Leased,
        "lease_lost" => BackendError::LeaseLost,
        "conflict" => BackendError::Conflict,
        _ => BackendError::Rejected(message),
    }
}

fn parse<'a, T: Deserialize<'a>>(body: &'a str) -> Result<T, BackendError> {
    serde_json::from_str(body).map_err(|_| BackendError::Rejected("unexpected answer".into()))
}

fn quoted(version: &str) -> String {
    format!("\"{version}\"")
}

impl Backend for HttpBackend {
    async fn list(&self) -> Result<Vec<DocInfo>, BackendError> {
        let reply = self.send("GET", &self.base, &[], None).await?;
        let entries: Vec<DocEntry> = parse(&reply.body)?;
        Ok(entries
            .into_iter()
            .map(|e| DocInfo {
                id: e.id,
                modified: e.modified,
            })
            .collect())
    }

    async fn create(&self, id: &str, text: Option<&str>) -> Result<String, BackendError> {
        let body = match text {
            Some(text) => json!({ "id": id, "content": text }),
            None => json!({ "id": id }),
        };
        let reply = self.send("POST", &self.base, &[], Some(body)).await?;
        Ok(parse::<VersionBody>(&reply.body)?.version)
    }

    async fn load(&self, id: &str) -> Result<Loaded, BackendError> {
        let reply = self.send("GET", &self.doc_url(id), &[], None).await?;
        let doc: DocBody = parse(&reply.body)?;
        Ok(Loaded {
            text: doc.content,
            version: doc.version,
        })
    }

    async fn poll(&self, id: &str, version: &str) -> Result<Option<Loaded>, BackendError> {
        let tag = quoted(version);
        let headers = [("If-None-Match", tag.as_str())];
        let reply = self.send("GET", &self.doc_url(id), &headers, None).await?;
        if reply.status == 304 {
            return Ok(None);
        }
        let doc: DocBody = parse(&reply.body)?;
        Ok(Some(Loaded {
            text: doc.content,
            version: doc.version,
        }))
    }

    async fn claim(
        &self,
        id: &str,
        lease: Option<&str>,
        take_over: bool,
    ) -> Result<Claimed, BackendError> {
        let url = format!("{}/lease", self.doc_url(id));
        let body = json!({ "lease": lease, "take_over": take_over });
        let reply = self.send("POST", &url, &[], Some(body)).await?;
        let claimed: LeaseBody = parse(&reply.body)?;
        Ok(Claimed {
            lease: claimed.lease,
            version: claimed.version,
        })
    }

    async fn save(
        &self,
        id: &str,
        lease: &str,
        version: &str,
        text: &str,
    ) -> Result<String, BackendError> {
        let tag = quoted(version);
        let headers = [("If-Match", tag.as_str()), (LEASE_HEADER, lease)];
        let body = json!({ "content": text });
        let reply = self
            .send("PUT", &self.doc_url(id), &headers, Some(body))
            .await?;
        Ok(parse::<VersionBody>(&reply.body)?.version)
    }

    fn release(&self, id: &str, lease: &str) {
        let url = format!("{}/lease", self.doc_url(id));
        // `keepalive` lets the request outlive the page that is closing.
        if let Ok(request) = self.request("DELETE", &url, &[(LEASE_HEADER, lease)], None, true) {
            let pending = window().fetch_with_request(&request);
            leptos::task::spawn_local(async move {
                let _ = JsFuture::from(pending).await;
            });
        }
    }
}
