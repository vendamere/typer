//! Layout: wrapping blocks into visual lines on a monospace grid and grouping lines into pages.
//!
//! Blocks are separated by one blank line. Paragraphs wrap at whitespace; whitespace at the end
//! of a line hangs past the margin, and words longer than a line are broken. Line breaks inside
//! a block (soft breaks from Markdown written elsewhere, or lines of a verbatim block) are kept.
//! Widths are measured per grapheme cluster with East Asian Width rules, so wide characters
//! take two columns.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::model::{Block, Document};

/// One visual line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// Chars `start..end` of a block (offsets as in [`crate::Pos`]).
    Text {
        block: usize,
        start: usize,
        end: usize,
    },
    /// The blank line between two blocks.
    Blank,
}

/// The cursor's visual position. `column` can equal the line width when the line is full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub lines: Vec<Line>,
    pub columns: usize,
    pub lines_per_page: usize,
    pub cursor: Cursor,
}

impl Layout {
    pub fn page_count(&self) -> usize {
        self.lines.len().div_ceil(self.lines_per_page).max(1)
    }

    /// The lines of page `page` (0-based).
    pub fn page(&self, page: usize) -> &[Line] {
        let start = (page * self.lines_per_page).min(self.lines.len());
        let end = (start + self.lines_per_page).min(self.lines.len());
        &self.lines[start..end]
    }

    pub fn page_of_line(&self, line: usize) -> usize {
        line / self.lines_per_page
    }

    /// The page holding the cursor.
    pub fn cursor_page(&self) -> usize {
        self.page_of_line(self.cursor.line)
    }
}

/// Lays out `doc` with `columns` columns per line and `lines_per_page` lines per page (both at
/// least 1). The cursor is at the end of the last block.
pub fn layout(doc: &Document, columns: usize, lines_per_page: usize) -> Layout {
    let columns = columns.max(1);
    let mut lines = Vec::new();
    let mut cursor = Cursor { line: 0, column: 0 };
    for (block, content) in doc.blocks.iter().enumerate() {
        if block > 0 {
            lines.push(Line::Blank);
        }
        let text = match content {
            Block::Paragraph(p) => p.text(),
            Block::Verbatim(text) => text.clone(),
        };
        let mut offset = 0;
        for hard_line in text.split('\n') {
            for (start, end, width) in wrap(hard_line, columns) {
                lines.push(Line::Text {
                    block,
                    start: offset + start,
                    end: offset + end,
                });
                cursor = Cursor {
                    line: lines.len() - 1,
                    column: width.min(columns),
                };
            }
            offset += hard_line.chars().count() + 1;
        }
    }
    Layout {
        lines,
        columns,
        lines_per_page: lines_per_page.max(1),
        cursor,
    }
}

/// Wraps one line of text, returning `(start, end, width)` for each visual line, with char
/// offsets. The width includes hanging whitespace.
fn wrap(text: &str, columns: usize) -> Vec<(usize, usize, usize)> {
    struct Grapheme {
        start: usize,
        width: usize,
        ws: bool,
    }
    let mut graphemes = Vec::new();
    let mut offset = 0;
    for g in text.graphemes(true) {
        graphemes.push(Grapheme {
            start: offset,
            width: g.width(),
            ws: g.chars().all(char::is_whitespace),
        });
        offset += g.chars().count();
    }
    let len = offset;

    let mut out = Vec::new();
    let mut line_start = 0;
    let mut width = 0;
    let mut i = 0;
    while i < graphemes.len() {
        if graphemes[i].ws {
            width += graphemes[i].width;
            i += 1;
            continue;
        }
        let word_start = i;
        while i < graphemes.len() && !graphemes[i].ws {
            i += 1;
        }
        let word = &graphemes[word_start..i];
        let word_width: usize = word.iter().map(|g| g.width).sum();
        if width + word_width <= columns {
            width += word_width;
            continue;
        }
        if word[0].start > line_start {
            out.push((line_start, word[0].start, width));
            line_start = word[0].start;
            width = 0;
        }
        if word_width <= columns {
            width = word_width;
            continue;
        }
        // Break a word longer than a line.
        for g in word {
            if width + g.width > columns && width > 0 {
                out.push((line_start, g.start, width));
                line_start = g.start;
                width = 0;
            }
            width += g.width;
        }
    }
    out.push((line_start, len, width));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrapped(text: &str, columns: usize) -> Vec<&str> {
        wrap(text, columns)
            .into_iter()
            .map(|(start, end, _)| {
                let from = text
                    .char_indices()
                    .nth(start)
                    .map_or(text.len(), |(b, _)| b);
                let to = text.char_indices().nth(end).map_or(text.len(), |(b, _)| b);
                &text[from..to]
            })
            .collect()
    }

    #[test]
    fn wraps_at_whitespace_with_hanging_spaces() {
        assert_eq!(wrapped("aaa bbb ccc", 7), ["aaa bbb ", "ccc"]);
        assert_eq!(wrapped("aaa    bbb", 6), ["aaa    ", "bbb"]);
        assert_eq!(wrapped("exactly", 7), ["exactly"]);
        assert_eq!(wrapped("", 7), [""]);
    }

    #[test]
    fn breaks_long_words() {
        assert_eq!(wrapped("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrapped("ab cdefghij", 4), ["ab ", "cdef", "ghij"]);
    }

    #[test]
    fn wide_characters_take_two_columns() {
        assert_eq!(wrapped("日本語のテキスト", 6), ["日本語", "のテキ", "スト"]);
    }

    #[test]
    fn graphemes_are_not_split() {
        assert_eq!(
            wrapped("e\u{301}e\u{301}e\u{301}", 2),
            ["e\u{301}e\u{301}", "e\u{301}"]
        );
    }
}
