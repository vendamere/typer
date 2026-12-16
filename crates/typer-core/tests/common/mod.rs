//! Fixtures shared by the format and Markdown tests.

use proptest::prelude::*;
use typer_core::{Block, Paragraph, Run, Style};

pub const PLAIN: Style = Style::PLAIN;
pub const BOLD: Style = Style {
    bold: true,
    ..Style::PLAIN
};
pub const ITALIC: Style = Style {
    italic: true,
    ..Style::PLAIN
};
pub const STRUCK: Style = Style {
    struck: true,
    ..Style::PLAIN
};

pub fn paragraph(runs: impl IntoIterator<Item = Run>) -> Block {
    Block::Paragraph(Paragraph::from_runs(runs))
}

pub fn style() -> impl Strategy<Value = Style> {
    (any::<bool>(), any::<bool>(), any::<bool>()).prop_map(|(bold, italic, struck)| Style {
        bold,
        italic,
        struck,
    })
}

/// Joins adjacent verbatim blocks with `separator`, as reading a file does, so documents never
/// have two in a row.
pub fn merge_verbatim(blocks: Vec<Block>, separator: &str) -> Vec<Block> {
    let mut merged: Vec<Block> = Vec::new();
    for block in blocks {
        match (merged.last_mut(), block) {
            (Some(Block::Verbatim(previous)), Block::Verbatim(text)) => {
                previous.push_str(separator);
                previous.push_str(&text);
            }
            (_, block) => merged.push(block),
        }
    }
    merged
}

/// Fails if what started at `start` took more than a few seconds. The inputs it is used
/// with take milliseconds in linear time, and minutes in quadratic time.
#[allow(dead_code)] // Not every test file uses it.
pub fn assert_within(start: std::time::Instant, what: &str) {
    let elapsed = start.elapsed();
    assert!(
        elapsed < std::time::Duration::from_secs(5),
        "{what} took {elapsed:?}"
    );
}
