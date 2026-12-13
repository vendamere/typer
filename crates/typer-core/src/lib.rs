//! Pure logic for typer: document model, editor state machine, strike motions,
//! layout/pagination and Markdown read/write.
//!
//! This crate does no I/O and must build for both native targets and
//! `wasm32-unknown-unknown`.
