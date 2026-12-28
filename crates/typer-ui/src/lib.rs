//! The typer UI: a Leptos client-side app.
//!
//! All editing happens in `typer-core`. This crate turns DOM events into
//! [`typer_core::InputEvent`]s and renders the layout that core computes. `keys`, `session`,
//! `render`, `route` and `autosave` don't touch the DOM and are tested natively; the DOM glue
//! is tested in a browser (`just test-ui`).

mod app;
mod autosave;
pub mod backend;
mod document;
mod http;
mod keys;
mod list;
mod render;
mod route;
pub mod selection;
pub mod session;
mod status;
mod storage;
mod tauri;
mod writer;

pub use app::{App, Standalone};
pub use document::{Access, DocumentPage, Timings};
pub use http::HttpBackend;
pub use tauri::TauriBackend;
pub use writer::Writer;
