//! Pure logic for typer: document model, editor state machine, strike motions,
//! layout/pagination, the native file format, and Markdown import/export.
//!
//! This crate does no I/O and must build for both native targets and
//! `wasm32-unknown-unknown`.

mod accent;
pub mod editor;
pub mod format;
pub mod layout;
pub mod markdown;
pub mod model;
mod motion;

pub use editor::{Editor, InputEvent, Mode, StrikeConfig};
pub use layout::{Cursor, Layout, Line, layout};
pub use model::{Block, Document, Paragraph, Pos, Range, Run, RunKind, Style, Unit};
pub use motion::Motion;
