//! Markdown import and export.
//!
//! typer stores documents in its own format ([`crate::format`]); Markdown is for exchanging
//! documents with other apps. Fidelity:
//!
//! - Markdown typer doesn't support (headings, lists, code, tables, links, inline HTML, ...) is
//!   imported as read-only verbatim blocks and tokens and exported byte-for-byte.
//! - Supported syntax is exported in one canonical form (`*italic*`, `**bold**`, `~~struck~~`,
//!   one blank line between blocks, `\n` line endings, a trailing newline).
//! - A stray marker that can't be written back unescaped without changing the meaning (next to
//!   an emphasis marker, say) is imported as ordinary text, and exported escaped.
//! - Import: soft line breaks become spaces (typer wraps text itself), and a line break made
//!   with two trailing spaces is lost; one made with a trailing backslash is kept as a token.
//! - Export: leading spaces become no-break spaces and an empty paragraph a line holding one
//!   no-break space, which Markdown keeps; import turns both back. When bold and italic cross
//!   inside a word, Markdown can't express it, and that paragraph is exported with bold and
//!   italic made uniform per word ([`crate::Paragraph::with_uniform_word_styles`]). Tokens that
//!   editing has put where Markdown can't hold them may lose emphasis, or become escaped text.
//!   Non-whitespace text and strikes never change within a paragraph.
//! - Export: a fence or raw HTML block left open is closed if anything follows it.
//!
//! Exporting and importing again gives back the same document, apart from those losses.

mod block;
mod inline;

use crate::model::Document;

/// Imports Markdown. Never fails: anything typer doesn't understand is kept verbatim.
pub fn import(src: &str) -> Document {
    block::import(src)
}

/// Exports a document as Markdown.
pub fn export(doc: &Document) -> String {
    block::export(doc)
}
