//! `TauriBackend`: the desktop app's commands (`apps/typer-desktop/src/commands.rs`).
//!
//! Each window belongs to one folder, which the app knows, so documents are named here just as
//! they are on the server.

use leptos::{prelude::window, task::spawn_local};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

use crate::backend::{Backend, BackendError, Claimed, DocInfo, Loaded};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI_INTERNALS__"], catch)]
    async fn invoke(command: &str, args: JsValue) -> Result<JsValue, JsValue>;
}

/// Set by the desktop app in every window: the folder its documents are in.
const FOLDER: &str = "__TYPER_FOLDER__";

#[derive(Clone, Debug)]
pub struct TauriBackend {
    folder: String,
}

#[derive(Deserialize)]
struct Failure {
    error: String,
    message: String,
}

impl TauriBackend {
    /// The backend, if this page is in the desktop app.
    pub fn detect() -> Option<TauriBackend> {
        let folder = js_sys::Reflect::get(&window(), &JsValue::from_str(FOLDER)).ok()?;
        Some(TauriBackend {
            folder: folder.as_string()?,
        })
    }
}

fn unexpected() -> BackendError {
    BackendError::Rejected("unexpected answer".into())
}

async fn call<T: DeserializeOwned>(command: &str, args: Value) -> Result<T, BackendError> {
    let args = js_sys::JSON::parse(&args.to_string()).map_err(|_| unexpected())?;
    match invoke(command, args).await {
        Ok(value) => from_js(&value).ok_or_else(unexpected),
        // A command that fails before it runs reports a plain string.
        Err(value) => Err(match from_js::<Failure>(&value) {
            Some(Failure { error, message }) => BackendError::from_code(&error, message),
            None => BackendError::Rejected(
                value
                    .as_string()
                    .unwrap_or_else(|| "the app didn't answer".into()),
            ),
        }),
    }
}

fn from_js<T: DeserializeOwned>(value: &JsValue) -> Option<T> {
    // `undefined` has no JSON.
    let json = js_sys::JSON::stringify(value)
        .ok()
        .and_then(|json| json.as_string())
        .unwrap_or_else(|| "null".into());
    serde_json::from_str(&json).ok()
}

impl Backend for TauriBackend {
    async fn list(&self) -> Result<Vec<DocInfo>, BackendError> {
        call("list", json!({})).await
    }

    async fn create(&self, id: &str, text: Option<&str>) -> Result<String, BackendError> {
        call("create", json!({ "id": id, "content": text })).await
    }

    async fn load(&self, id: &str) -> Result<Loaded, BackendError> {
        call("load", json!({ "id": id })).await
    }

    async fn poll(&self, id: &str, version: &str) -> Result<Option<Loaded>, BackendError> {
        call("poll", json!({ "id": id, "version": version })).await
    }

    async fn claim(
        &self,
        id: &str,
        lease: Option<&str>,
        take_over: bool,
    ) -> Result<Claimed, BackendError> {
        let args = json!({ "id": id, "lease": lease, "takeOver": take_over });
        call("claim", args).await
    }

    async fn save(
        &self,
        id: &str,
        lease: &str,
        version: &str,
        text: &str,
    ) -> Result<String, BackendError> {
        let args = json!({ "id": id, "lease": lease, "version": version, "content": text });
        call("save", args).await
    }

    fn release(&self, id: &str, lease: &str) {
        let args = json!({ "id": id, "lease": lease });
        spawn_local(async move {
            let _ = call::<()>("release", args).await;
        });
    }

    fn storage_key(&self, id: &str) -> String {
        format!("{}/{id}", self.folder)
    }

    fn flushed(&self, result: Result<(), String>) {
        let args = json!({ "problem": result.err() });
        spawn_local(async move {
            let _ = call::<()>("flushed", args).await;
        });
    }
}
