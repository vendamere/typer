//! Layout: wrapping blocks into visual lines on a monospace grid and grouping lines into pages.
//!
//! Blocks are separated by one blank line. Paragraphs wrap at whitespace, and words longer than a
//! line are broken. Whitespace fills a line up to the margin, and one whitespace character more
//! may hang past it (the space between the last word and the next line's first); any more starts
//! the next line. When the document ends in a hanging character, the cursor is on an empty line
//! after it, so every character typed or taken out at the end moves it. Line breaks inside
//! a block (soft breaks from Markdown written elsewhere, or lines of a verbatim block) are kept.
//! Widths are measured per grapheme cluster with East Asian Width rules, so wide characters
//! take two columns.
//!
//! Each block wraps independently, and edits only change the very end of the document (typing,
//! Backspace over trailing whitespace and breaks, an accent), so after each edit only the block
//! that is last, or was, needs wrapping again ([`Layout::update`]).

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
    /// How many blocks are laid out.
    blocks: usize,
    /// The index in `lines` of the last block's first line.
    last_block_line: usize,
    /// The last block's text.
    last_text: String,
}

impl Layout {
    /// Brings the layout up to date with `doc` after one edit by an [`crate::Editor`], giving the
    /// same result as a full [`layout`] while reading only the end of the document: the block
    /// that was last and any added after it, or, when a break was taken out, the block that has
    /// become last.
    ///
    /// Call it after every edit that changes the document. It can't catch up on several: a break
    /// taken out, text typed and a break put back leave the count and the last block as they
    /// were. For any other document or change, use [`layout`].
    pub fn update(&mut self, doc: &Document) {
        // The same text means this was a strike. The same length wouldn't: whitespace taken out
        // and a letter typed leave the length as it was.
        if self.blocks == doc.blocks.len()
            && let Some(last) = doc.blocks.last()
            && block_text(last) == self.last_text
        {
            return;
        }
        let from = self.blocks.min(doc.blocks.len()).saturating_sub(1);
        let mut start = self.last_block_line;
        if from + 1 < self.blocks {
            // A break was taken out, so find where the new last block starts.
            for (i, line) in self.lines[..start].iter().enumerate().rev() {
                if let Line::Text { block, .. } = *line {
                    if block < from {
                        break;
                    }
                    start = i;
                }
            }
        }
        self.lines.truncate(start);
        self.append_blocks(doc, from);
    }

    /// Lays out the blocks of `doc` from `from` on, after the lines already there.
    fn append_blocks(&mut self, doc: &Document, from: usize) {
        for (block, content) in doc.blocks.iter().enumerate().skip(from) {
            // When re-wrapping, the blank line before block `from` is still there.
            if block > 0 && block >= self.blocks {
                self.lines.push(Line::Blank);
            }
            self.last_block_line = self.lines.len();
            let text = block_text(content);
            let mut offset = 0;
            let mut hanging = false;
            for hard_line in text.split('\n') {
                let (lines, hangs) = wrap(hard_line, self.columns);
                hanging = hangs;
                for (start, end, width) in lines {
                    self.lines.push(Line::Text {
                        block,
                        start: offset + start,
                        end: offset + end,
                    });
                    self.cursor = Cursor {
                        line: self.lines.len() - 1,
                        column: width.min(self.columns),
                    };
                }
                offset += hard_line.chars().count() + 1;
            }
            // The cursor goes past a hanging char at the end of the document onto a line of its
            // own. Anywhere else nothing needs it, and it would just be one more blank line.
            if hanging && block + 1 == doc.blocks.len() {
                let end = offset - 1;
                self.lines.push(Line::Text {
                    block,
                    start: end,
                    end,
                });
                self.cursor = Cursor {
                    line: self.lines.len() - 1,
                    column: 0,
                };
            }
            self.last_text = text;
        }
        self.blocks = doc.blocks.len();
    }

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
/// least 1). The cursor is at the end of the last block. This reads the whole document; after
/// an edit, use [`Layout::update`].
pub fn layout(doc: &Document, columns: usize, lines_per_page: usize) -> Layout {
    let mut layout = Layout {
        lines: Vec::new(),
        columns: columns.max(1),
        lines_per_page: lines_per_page.max(1),
        cursor: Cursor { line: 0, column: 0 },
        blocks: 0,
        last_block_line: 0,
        last_text: String::new(),
    };
    layout.append_blocks(doc, 0);
    layout
}

/// A block's text, as offsets in [`Line`] count it.
fn block_text(block: &Block) -> String {
    match block {
        Block::Paragraph(p) => p.text(),
        Block::Verbatim(text) => text.clone(),
    }
}

/// Wraps one line of text, returning `(start, end, width)` for each visual line, with char
/// offsets. The width leaves out a hanging whitespace character, so it is at most `columns`
/// unless a single grapheme is wider than that. Also returns whether the last line ends in a
/// hanging char.
fn wrap(text: &str, columns: usize) -> (Vec<(usize, usize, usize)>, bool) {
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
    // The line ends in a whitespace character past the margin, so nothing more fits on it.
    let mut hanging = false;
    let mut i = 0;
    while i < graphemes.len() {
        if graphemes[i].ws {
            let g = &graphemes[i];
            if hanging {
                out.push((line_start, g.start, width));
                line_start = g.start;
                width = 0;
                hanging = false;
            }
            // On an empty line it is placed even if it is wider than the line.
            if width == 0 || width + g.width <= columns {
                width += g.width;
            } else {
                hanging = true;
            }
            i += 1;
            continue;
        }
        let word_start = i;
        while i < graphemes.len() && !graphemes[i].ws {
            i += 1;
        }
        let word = &graphemes[word_start..i];
        let word_width: usize = word.iter().map(|g| g.width).sum();
        if !hanging && width + word_width <= columns {
            width += word_width;
            continue;
        }
        hanging = false;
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
    (out, hanging)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrapped(text: &str, columns: usize) -> Vec<&str> {
        wrap(text, columns)
            .0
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
    fn wraps_at_whitespace_with_one_hanging_char() {
        assert_eq!(wrapped("aaa bbb ccc", 7), ["aaa bbb ", "ccc"]);
        assert_eq!(wrapped("aaa    bbb", 6), ["aaa    ", "bbb"]);
        assert_eq!(wrapped("exactly", 7), ["exactly"]);
        assert_eq!(wrapped("", 7), [""]);
    }

    #[test]
    fn whitespace_past_the_hanging_char_starts_the_next_line() {
        assert_eq!(wrapped("aaa      bbb", 6), ["aaa    ", "  bbb"]);
        assert_eq!(wrapped("aa        ", 3), ["aa  ", "    ", "  "]);
    }

    #[test]
    fn a_hanging_char_is_reported_and_left_out_of_the_width() {
        assert_eq!(wrap("exactly ", 7), (vec![(0, 8, 7)], true));
        assert_eq!(wrap("exactly", 7), (vec![(0, 7, 7)], false));
        assert_eq!(wrapped("exactly  ", 7), ["exactly ", " "]);
        assert_eq!(wrapped("abc ", 7), ["abc "]);
    }

    #[test]
    fn whitespace_wider_than_a_line_still_takes_one() {
        assert_eq!(
            wrapped("\u{3000}\u{3000}\u{3000}", 1),
            ["\u{3000}\u{3000}", "\u{3000}"]
        );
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
