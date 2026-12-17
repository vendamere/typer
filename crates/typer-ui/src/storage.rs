//! What a tab keeps in the browser: unsaved text (`localStorage`, so it outlives the tab) and
//! its lease tokens (`sessionStorage`, so a reload of the same tab claims its own lease back,
//! while another tab doesn't share it).
//!
//! Storage can be missing or full (a private window, say). Then nothing is kept, and the page
//! works as before.

use leptos::prelude::window;
use serde::{Deserialize, Serialize};
use web_sys::Storage;

/// Text that hadn't been saved yet, and the version it carries on from.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Draft {
    pub base: String,
    pub text: String,
}

/// A `Draft` being written, borrowing its text rather than copying it.
#[derive(Serialize)]
struct DraftRef<'a> {
    base: &'a str,
    text: &'a str,
}

fn local() -> Option<Storage> {
    window().local_storage().ok().flatten()
}

fn session() -> Option<Storage> {
    window().session_storage().ok().flatten()
}

fn draft_key(id: &str) -> String {
    format!("typer:draft:{id}")
}

fn lease_key(id: &str) -> String {
    format!("typer:lease:{id}")
}

pub fn draft(id: &str) -> Option<Draft> {
    let json = local()?.get_item(&draft_key(id)).ok().flatten()?;
    serde_json::from_str(&json).ok()
}

/// Keeps `text`, which carries on from version `base`.
pub fn keep_draft(id: &str, base: &str, text: &str) {
    if let (Some(storage), Ok(json)) = (local(), serde_json::to_string(&DraftRef { base, text })) {
        let _ = storage.set_item(&draft_key(id), &json);
    }
}

pub fn clear_draft(id: &str) {
    if let Some(storage) = local() {
        let _ = storage.remove_item(&draft_key(id));
    }
}

pub fn lease(id: &str) -> Option<String> {
    session()?.get_item(&lease_key(id)).ok().flatten()
}

pub fn keep_lease(id: &str, lease: &str) {
    if let Some(storage) = session() {
        let _ = storage.set_item(&lease_key(id), lease);
    }
}
