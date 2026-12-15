//! The typer UI: a Leptos client-side app.
//!
//! All editing happens in `typer-core`. This crate turns DOM events into
//! [`typer_core::InputEvent`]s and renders the layout that core computes. `keys`, `session`
//! and `render` don't touch the DOM and are tested natively; the DOM glue is tested in a
//! browser (`just test-ui`).

mod app;
pub mod backend;
mod keys;
mod render;
pub mod selection;
mod session;
mod status;
mod writer;

pub use app::App;
pub use writer::Writer;
