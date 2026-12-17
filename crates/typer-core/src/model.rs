//! Document model: blocks, paragraphs and styled runs.
//!
//! A [`Paragraph`] is always kept in canonical form, which is what makes Markdown round-trip
//! exactly:
//!
//! - no empty runs, and adjacent runs with the same kind and style are merged (except hard
//!   breaks, and tokens that would read as a hard break if merged);
//! - whitespace never carries a style of its own. A whitespace character has a flag (bold, italic,
//!   struck) only when the nearest non-whitespace on *both* sides has it. So styled spans never
//!   start or end with whitespace, and whitespace between two struck words is struck, merging the
//!   spans (`~~a b~~`, not `~~a~~ ~~b~~`).

use std::ops;

use unicode_segmentation::UnicodeSegmentation;

/// Inline style flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub struck: bool,
}

impl Style {
    pub const PLAIN: Style = Style {
        bold: false,
        italic: false,
        struck: false,
    };

    fn intersect(self, other: Style) -> Style {
        Style {
            bold: self.bold && other.bold,
            italic: self.italic && other.italic,
            struck: self.struck && other.struck,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RunKind {
    /// Text typed in typer, or parsed from Markdown that typer supports.
    Text,
    /// An inline construct typer doesn't support (link, code span, inline HTML, entity, stray
    /// delimiter, ...), kept byte-for-byte as its Markdown source. It is atomic: a strike covers
    /// all of it or none of it.
    Verbatim,
}

/// A styled run of text within a paragraph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub kind: RunKind,
    pub text: String,
    pub style: Style,
}

impl Run {
    pub fn text(text: impl Into<String>, style: Style) -> Run {
        Run {
            kind: RunKind::Text,
            text: text.into(),
            style,
        }
    }

    pub fn verbatim(text: impl Into<String>, style: Style) -> Run {
        Run {
            kind: RunKind::Verbatim,
            text: text.into(),
            style,
        }
    }

    pub(crate) fn is_hard_break(&self) -> bool {
        self.kind == RunKind::Verbatim && self.text == HARD_BREAK
    }
}

/// A Markdown hard line break (backslash at the end of a line). It is kept as a verbatim token
/// but behaves like whitespace, and is never merged with neighbouring tokens.
pub(crate) const HARD_BREAK: &str = "\\\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CellKind {
    Text,
    Token(u32),
    HardBreak(u32),
}

/// One character of a paragraph, used while editing it.
#[derive(Clone, Copy, Debug)]
struct Cell {
    ch: char,
    style: Style,
    kind: CellKind,
}

impl Cell {
    fn is_ws(&self) -> bool {
        match self.kind {
            CellKind::Text => self.ch.is_whitespace(),
            CellKind::Token(_) => false,
            CellKind::HardBreak(_) => true,
        }
    }
}

/// The smallest strikeable piece of a paragraph: a grapheme cluster of text, or a whole verbatim
/// token. Offsets are in chars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit {
    pub start: usize,
    pub end: usize,
    pub ws: bool,
    pub struck: bool,
}

/// A paragraph: a sequence of styled runs, always in canonical form (see the module docs).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paragraph {
    runs: Vec<Run>,
}

impl Paragraph {
    pub fn new() -> Paragraph {
        Paragraph::default()
    }

    /// Builds a paragraph from runs, normalizing them into canonical form.
    pub fn from_runs(runs: impl IntoIterator<Item = Run>) -> Paragraph {
        let runs: Vec<Run> = runs.into_iter().collect();
        Paragraph::from_cells(to_cells(&runs))
    }

    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// Length in chars.
    pub fn len(&self) -> usize {
        self.runs.iter().map(|r| r.text.chars().count()).sum()
    }

    /// The paragraph's characters, with verbatim tokens as their raw source.
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }

    /// Appends text in the given style.
    pub fn push_text(&mut self, text: &str, style: Style) {
        if text.is_empty() {
            return;
        }
        let mut cells = self.cells();
        cells.extend(text.chars().map(|ch| Cell {
            ch: unix_line_ending(ch, CellKind::Text),
            style,
            kind: CellKind::Text,
        }));
        *self = Paragraph::from_cells(cells);
    }

    pub fn units(&self) -> Vec<Unit> {
        units_of(&self.cells())
    }

    /// Replaces the last char, keeping its style: only for the accent menu's replacement of a
    /// letter just typed, so both chars are one-column non-whitespace and nothing needs
    /// normalizing.
    pub(crate) fn replace_last_char(&mut self, ch: char) {
        if let Some(run) = self.runs.last_mut()
            && run.kind == RunKind::Text
        {
            run.text.pop();
            run.text.push(ch);
        }
    }

    /// True if the paragraph ends in whitespace text, which Backspace takes out. A hard break
    /// doesn't count: it is verbatim.
    pub(crate) fn ends_in_whitespace(&self) -> bool {
        self.runs
            .last()
            .filter(|run| run.kind == RunKind::Text)
            .and_then(|run| run.text.graphemes(true).next_back())
            .is_some_and(is_whitespace_cluster)
    }

    /// Removes the last char if the paragraph ends in whitespace, and returns whether it did.
    /// Apart from the break before an empty paragraph, nothing else is ever removed.
    pub(crate) fn pop_whitespace(&mut self) -> bool {
        if !self.ends_in_whitespace() {
            return false;
        }
        let mut cells = self.cells();
        cells.pop();
        *self = Paragraph::from_cells(cells);
        true
    }

    /// Strikes every non-whitespace unit that overlaps `range` (char offsets). Returns whether
    /// anything changed.
    pub fn strike(&mut self, range: ops::Range<usize>) -> bool {
        let mut cells = self.cells();
        let mut changed = false;
        for unit in strikeable(&units_of(&cells), range) {
            // Whitespace in a cluster (a space carrying a combining mark) can't be struck: it
            // takes its style from its neighbours.
            for cell in cells[unit.start..unit.end]
                .iter_mut()
                .filter(|c| !c.is_ws())
            {
                changed |= !cell.style.struck;
                cell.style.struck = true;
            }
        }
        // Only non-whitespace can change, so if nothing did the paragraph is already canonical.
        if changed {
            *self = Paragraph::from_cells(cells);
        }
        changed
    }

    /// True if `range` (char offsets) overlaps any non-whitespace unit, i.e. if [`Self::strike`]
    /// would cover something.
    pub(crate) fn touches(&self, range: ops::Range<usize>) -> bool {
        strikeable(&self.units(), range).next().is_some()
    }

    /// A copy in which bold and italic are uniform within each word (a maximal run of
    /// non-whitespace units): a word is bold or italic if any part of it is. Text and strikes are
    /// unchanged. This is how a paragraph is exported to Markdown when bold and italic cross inside a word in
    /// a way Markdown emphasis can't express (see [`crate::markdown`]).
    pub fn with_uniform_word_styles(&self) -> Paragraph {
        let mut cells = self.cells();
        for word in cells.split_mut(Cell::is_ws) {
            let bold = word.iter().any(|c| c.style.bold);
            let italic = word.iter().any(|c| c.style.italic);
            for cell in word {
                cell.style.bold = bold;
                cell.style.italic = italic;
            }
        }
        Paragraph::from_cells(cells)
    }

    /// Number of whitespace-separated words, not counting fully struck words.
    pub fn word_count(&self) -> usize {
        // The empty pieces `split` yields count as fully struck, so they are skipped.
        self.units()
            .split(|u| u.ws)
            .filter(|word| !all_struck(word))
            .count()
    }

    /// True if there is no unstruck non-whitespace text.
    pub fn is_fully_struck(&self) -> bool {
        all_struck(&self.units())
    }

    fn cells(&self) -> Vec<Cell> {
        to_cells(&self.runs)
    }

    fn from_cells(mut cells: Vec<Cell>) -> Paragraph {
        // Whitespace takes only the flags shared by its nearest non-whitespace neighbours.
        let mut left = Vec::with_capacity(cells.len());
        let mut nearest = None;
        for cell in &cells {
            left.push(nearest);
            if !cell.is_ws() {
                nearest = Some(cell.style);
            }
        }
        let mut nearest = None;
        for (cell, left) in cells.iter_mut().zip(left).rev() {
            if cell.is_ws() {
                cell.style = match (left, nearest) {
                    (Some(l), Some(r)) => Style::intersect(l, r),
                    _ => Style::PLAIN,
                };
            } else {
                nearest = Some(cell.style);
            }
        }

        // Group cells into runs. Tokens merge with adjacent tokens of the same style, but each
        // hard break stays its own run.
        #[derive(PartialEq)]
        enum Group {
            Text,
            Token,
            HardBreak(u32),
        }
        let mut runs: Vec<Run> = Vec::new();
        let mut prev: Option<(Style, Group)> = None;
        // Indices of the runs made of tokens (and not hard breaks).
        let mut token_runs = Vec::new();
        for cell in cells {
            let group = match cell.kind {
                CellKind::Text => Group::Text,
                CellKind::Token(_) => Group::Token,
                CellKind::HardBreak(id) => Group::HardBreak(id),
            };
            let key = (cell.style, group);
            match runs.last_mut() {
                Some(run) if prev.as_ref() == Some(&key) => run.text.push(cell.ch),
                _ => {
                    if key.1 == Group::Token {
                        token_runs.push(runs.len());
                    }
                    let kind = match key.1 {
                        Group::Text => RunKind::Text,
                        _ => RunKind::Verbatim,
                    };
                    runs.push(Run {
                        kind,
                        text: cell.ch.to_string(),
                        style: cell.style,
                    });
                    prev = Some(key);
                }
            }
        }
        // Tokens that would merge into the exact source of a hard break stay two tokens: merged,
        // they would be read as a hard break, which is whitespace, and lose their style.
        if token_runs.iter().any(|&i| runs[i].text == HARD_BREAK) {
            let mut split = Vec::with_capacity(runs.len() + 1);
            for (i, mut run) in runs.into_iter().enumerate() {
                if run.text == HARD_BREAK && token_runs.binary_search(&i).is_ok() {
                    let newline = Run::verbatim(run.text.split_off(1), run.style);
                    split.push(run);
                    split.push(newline);
                } else {
                    split.push(run);
                }
            }
            runs = split;
        }
        Paragraph { runs }
    }
}

/// True if every unit is whitespace or struck.
pub(crate) fn all_struck(units: &[Unit]) -> bool {
    units.iter().all(|u| u.ws || u.struck)
}

/// True if a grapheme cluster counts as whitespace: all of it has to be.
pub(crate) fn is_whitespace_cluster(grapheme: &str) -> bool {
    grapheme.chars().all(char::is_whitespace)
}

/// The non-whitespace units that overlap `range` (char offsets): what a strike of it covers.
fn strikeable(units: &[Unit], range: ops::Range<usize>) -> impl Iterator<Item = &Unit> {
    units
        .iter()
        .filter(move |u| !u.ws && u.start < range.end && u.end > range.start)
}

/// Appends a char to the last run if that is text in the same style, or else starts a text run.
pub(crate) fn push_text_char(runs: &mut Vec<Run>, c: char, style: Style) {
    match runs.last_mut() {
        Some(run) if run.kind == RunKind::Text && run.style == style => run.text.push(c),
        _ => runs.push(Run::text(c, style)),
    }
}

/// A paragraph never holds a carriage return: in text it is whitespace, and in a token's Markdown
/// source a line ending.
fn unix_line_ending(ch: char, kind: CellKind) -> char {
    match (ch, kind) {
        ('\r', CellKind::Text) => ' ',
        ('\r', _) => '\n',
        _ => ch,
    }
}

fn to_cells(runs: &[Run]) -> Vec<Cell> {
    let mut cells = Vec::new();
    for (id, run) in (0u32..).zip(runs) {
        let kind = match run.kind {
            RunKind::Text => CellKind::Text,
            RunKind::Verbatim if run.is_hard_break() => CellKind::HardBreak(id),
            RunKind::Verbatim => CellKind::Token(id),
        };
        cells.extend(run.text.chars().map(|ch| Cell {
            ch: unix_line_ending(ch, kind),
            style: run.style,
            kind,
        }));
    }
    cells
}

fn units_of(cells: &[Cell]) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut i = 0;
    while i < cells.len() {
        let start = i;
        if cells[start].kind == CellKind::Text {
            while i < cells.len() && cells[i].kind == CellKind::Text {
                i += 1;
            }
            let text: String = cells[start..i].iter().map(|c| c.ch).collect();
            let mut offset = start;
            for grapheme in text.graphemes(true) {
                let end = offset + grapheme.chars().count();
                let ws = is_whitespace_cluster(grapheme);
                units.push(Unit {
                    start: offset,
                    end,
                    ws,
                    // A cluster mixing whitespace and marks is judged on the marks, the only
                    // chars a strike can change.
                    struck: cells[offset..end]
                        .iter()
                        .filter(|c| ws || !c.is_ws())
                        .all(|c| c.style.struck),
                });
                offset = end;
            }
        } else {
            while i < cells.len() && cells[i].kind == cells[start].kind {
                i += 1;
            }
            units.push(Unit {
                start,
                end: i,
                ws: cells[start].is_ws(),
                struck: cells[start].style.struck,
            });
        }
    }
    units
}

/// A top-level block of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Paragraph(Paragraph),
    /// Markdown that typer doesn't support (heading, list, code block, table, ...), shown
    /// read-only and saved back byte-for-byte. Lines are separated by `\n`, with no trailing
    /// newline.
    Verbatim(String),
}

impl Block {
    pub fn as_paragraph(&self) -> Option<&Paragraph> {
        match self {
            Block::Paragraph(p) => Some(p),
            Block::Verbatim(_) => None,
        }
    }

    /// The block's characters, as offsets in a [`Pos`] count them.
    pub fn text(&self) -> String {
        match self {
            Block::Paragraph(p) => p.text(),
            Block::Verbatim(text) => text.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    pub blocks: Vec<Block>,
}

impl Document {
    pub fn paragraph(&self, block: usize) -> Option<&Paragraph> {
        self.blocks.get(block).and_then(Block::as_paragraph)
    }

    /// Number of whitespace-separated words in paragraphs, not counting fully struck words.
    pub fn word_count(&self) -> usize {
        self.blocks
            .iter()
            .filter_map(Block::as_paragraph)
            .map(Paragraph::word_count)
            .sum()
    }
}

/// A position in a document: block index and char offset within the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub block: usize,
    pub offset: usize,
}

impl Pos {
    pub fn new(block: usize, offset: usize) -> Pos {
        Pos { block, offset }
    }
}

/// A half-open range of positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Range {
    pub start: Pos,
    pub end: Pos,
}

impl Range {
    pub fn new(start: Pos, end: Pos) -> Range {
        Range { start, end }
    }

    /// The char offsets this range covers in `block`, or `None` if it doesn't reach that block.
    /// Where it carries on past the block, the end is `usize::MAX`.
    pub fn in_block(self, block: usize) -> Option<ops::Range<usize>> {
        if !(self.start.block..=self.end.block).contains(&block) {
            return None;
        }
        let start = if block == self.start.block {
            self.start.offset
        } else {
            0
        };
        let end = if block == self.end.block {
            self.end.offset
        } else {
            usize::MAX
        };
        Some(start..end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOLD: Style = Style {
        bold: true,
        ..Style::PLAIN
    };
    const STRUCK: Style = Style {
        struck: true,
        ..Style::PLAIN
    };

    #[test]
    fn merges_adjacent_runs_with_same_style() {
        let p = Paragraph::from_runs([
            Run::text("a", Style::PLAIN),
            Run::text("b", Style::PLAIN),
            Run::text("", BOLD),
        ]);
        assert_eq!(p.runs(), [Run::text("ab", Style::PLAIN)]);
    }

    #[test]
    fn whitespace_at_style_edges_is_unstyled() {
        let p = Paragraph::from_runs([Run::text(" a ", BOLD), Run::text("b", Style::PLAIN)]);
        assert_eq!(
            p.runs(),
            [
                Run::text(" ", Style::PLAIN),
                Run::text("a", BOLD),
                Run::text(" b", Style::PLAIN),
            ]
        );
    }

    #[test]
    fn whitespace_between_styled_text_takes_the_style() {
        let p = Paragraph::from_runs([
            Run::text("a", STRUCK),
            Run::text("  ", Style::PLAIN),
            Run::text("b", STRUCK),
        ]);
        assert_eq!(p.runs(), [Run::text("a  b", STRUCK)]);
    }

    #[test]
    fn strike_covers_whole_tokens_and_graphemes() {
        let mut p = Paragraph::from_runs([
            Run::text("e\u{301}x ", Style::PLAIN),
            Run::verbatim("[link](url)", Style::PLAIN),
        ]);
        assert!(p.strike(1..2));
        assert!(p.strike(5..6));
        assert_eq!(
            p.runs(),
            [
                Run::text("e\u{301}", STRUCK),
                Run::text("x ", Style::PLAIN),
                Run::verbatim("[link](url)", STRUCK),
            ]
        );
        assert!(
            !p.strike(0..1),
            "striking struck text again changes nothing"
        );
    }

    #[test]
    fn hard_breaks_are_whitespace_and_never_merge() {
        let p = Paragraph::from_runs([
            Run::verbatim("`a`", STRUCK),
            Run::verbatim(HARD_BREAK, STRUCK),
            Run::verbatim(HARD_BREAK, STRUCK),
            Run::verbatim("`b`", STRUCK),
        ]);
        assert_eq!(p.runs().len(), 4);
        assert!(p.units()[1].ws);
    }

    #[test]
    fn word_count_skips_struck_words() {
        let mut p = Paragraph::new();
        p.push_text("one two three", Style::PLAIN);
        p.strike(4..7);
        let doc = Document {
            blocks: vec![Block::Paragraph(p), Block::Verbatim("# Not counted".into())],
        };
        assert_eq!(doc.word_count(), 2);
    }
}
