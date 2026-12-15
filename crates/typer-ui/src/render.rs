//! What each screen row shows: styled pieces of text, each knowing where it is in the document.

use typer_core::{Block, Line, Range, RunKind, Style};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::session::Session;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub block: usize,
    /// Char offset in the block.
    pub offset: usize,
    pub text: String,
    pub style: Style,
    pub verbatim: bool,
    /// Part of a strike waiting to be confirmed.
    pub preview: bool,
    /// Set for a wide grapheme, which gets a box this many columns wide: fallback fonts don't
    /// draw them at exactly two columns, and the cursor would drift.
    pub width: Option<usize>,
}

impl Segment {
    pub fn class(&self) -> String {
        [
            (self.style.bold, "bold"),
            (self.style.italic, "italic"),
            (self.style.struck, "struck"),
            (self.verbatim, "verbatim"),
            (self.preview, "preview"),
            (self.width.is_some(), "wide"),
        ]
        .into_iter()
        .filter_map(|(on, class)| on.then_some(class))
        .collect::<Vec<_>>()
        .join(" ")
    }
}

/// The screen's rows, top to bottom. Rows with no text are empty.
///
/// Each block in view is read in a single pass, however many rows it fills: finding each row's
/// text from the start of the block would make a key press cost a scan of the paragraph per row.
pub fn rows(session: &Session) -> Vec<Vec<Segment>> {
    let layout = session.layout();
    let top = session.top();
    let blocks = &session.editor().document().blocks;
    let visible: Vec<VisibleLine> = (0..layout.lines_per_page)
        .filter_map(|row| {
            let line = usize::try_from(top + row as isize).ok()?;
            match *layout.lines.get(line)? {
                Line::Text { block, start, end } => Some(VisibleLine {
                    row,
                    block,
                    start,
                    end,
                }),
                Line::Blank => None,
            }
        })
        .collect();

    let mut rows = vec![Vec::new(); layout.lines_per_page];
    for lines in visible.chunk_by(|a, b| a.block == b.block) {
        let block = lines[0].block;
        fill_rows(&mut rows, &blocks[block], lines, session.preview());
    }
    rows
}

#[derive(Clone, Copy)]
struct VisibleLine {
    row: usize,
    block: usize,
    start: usize,
    end: usize,
}

/// Fills in the rows showing `lines`, which are consecutive lines of the block `content`.
fn fill_rows(
    rows: &mut [Vec<Segment>],
    content: &Block,
    lines: &[VisibleLine],
    preview: Option<Range>,
) {
    let block = lines[0].block;
    let (runs, highlighted): (Vec<(&str, Style, bool)>, _) = match content {
        // Verbatim blocks can't be struck, so they are never highlighted.
        Block::Verbatim(text) => (vec![(text.as_str(), Style::PLAIN, true)], None),
        Block::Paragraph(paragraph) => (
            paragraph
                .runs()
                .iter()
                .map(|run| (run.text.as_str(), run.style, run.kind == RunKind::Verbatim))
                .collect(),
            preview
                .filter(|r| (r.start.block..=r.end.block).contains(&block))
                .map(|r| {
                    let from = if r.start.block == block {
                        r.start.offset
                    } else {
                        0
                    };
                    let to = if r.end.block == block {
                        r.end.offset
                    } else {
                        usize::MAX
                    };
                    from..to
                }),
        ),
    };

    // Lines and runs are both in document order, so neither is ever gone back over.
    let mut lines = lines.iter().peekable();
    let mut run_start = 0;
    for (text, style, verbatim) in runs {
        if lines.peek().is_none() {
            break;
        }
        let run_end = run_start + text.chars().count();
        // `rest` is the text of the run from char offset `at` on.
        let (mut rest, mut at) = (text, run_start);
        while let Some(&&line) = lines.peek() {
            if line.start >= run_end {
                break;
            }
            let mut from = line.start.max(run_start);
            let to = line.end.min(run_end);
            while from < to {
                let mut until = to;
                let mut preview = false;
                if let Some(h) = &highlighted {
                    preview = h.contains(&from);
                    for edge in [h.start, h.end] {
                        if from < edge && edge < until {
                            until = edge;
                        }
                    }
                }
                let (piece, after) = split_chars(split_chars(rest, from - at).1, until - from);
                let segment = Segment {
                    block,
                    offset: from,
                    text: piece.to_owned(),
                    style,
                    verbatim,
                    preview,
                    width: None,
                };
                push_split_at_wide(&mut rows[line.row], segment);
                (rest, at, from) = (after, until, until);
            }
            if line.end > run_end {
                // The line carries on into the next run.
                break;
            }
            lines.next();
        }
        run_start = run_end;
    }
}

/// Splits `text` after `n` chars.
fn split_chars(text: &str, n: usize) -> (&str, &str) {
    let mut chars = text.chars();
    if n > 0 {
        chars.nth(n - 1);
    }
    let after = chars.as_str();
    (&text[..text.len() - after.len()], after)
}

/// Pushes `piece`, giving each wide grapheme in it a segment of its own.
fn push_split_at_wide(out: &mut Vec<Segment>, piece: Segment) {
    if piece.text.is_empty() {
        return;
    }
    if piece.text.is_ascii() {
        out.push(piece);
        return;
    }
    let mut offset = piece.offset;
    let mut narrow = Segment {
        text: String::new(),
        ..piece.clone()
    };
    for grapheme in piece.text.graphemes(true) {
        let width = grapheme.width();
        let chars = grapheme.chars().count();
        if width > 1 {
            if !narrow.text.is_empty() {
                out.push(narrow.clone());
                narrow.text.clear();
            }
            out.push(Segment {
                offset,
                text: grapheme.to_owned(),
                width: Some(width),
                ..piece.clone()
            });
            narrow.offset = offset + chars;
        } else {
            narrow.text.push_str(grapheme);
        }
        offset += chars;
    }
    if !narrow.text.is_empty() {
        out.push(narrow);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use typer_core::{InputEvent, format};

    fn session(body: &str, columns: usize) -> Session {
        let doc = format::parse(&format!("{}\n{body}", format::HEADER)).unwrap();
        Session::new(doc, columns, 30)
    }

    fn pieces(session: &Session) -> Vec<Segment> {
        rows(session).into_iter().flatten().collect()
    }

    #[test]
    fn segments_carry_their_position_and_style() {
        let s = session("one *two* ~three~ `[x](y)`\n", 72);
        let found: Vec<_> = pieces(&s)
            .into_iter()
            .map(|p| (p.offset, p.text.clone(), p.class()))
            .collect();
        let expected = [
            (0, "one ", ""),
            (4, "two", "bold"),
            (7, " ", ""),
            (8, "three", "struck"),
            (13, " ", ""),
            (14, "[x](y)", "verbatim"),
        ];
        assert_eq!(
            found,
            expected.map(|(o, t, c)| (o, t.to_owned(), c.to_owned()))
        );
    }

    #[test]
    fn every_segment_matches_the_document_at_its_offset() {
        let body =
            ">|# 見出し\n>|two\nplain *bold 日本語🚆* e\u{301} café _wrapped line_ end\n\nlast\n";
        for columns in 2..24 {
            let s = session(body, columns);
            for piece in pieces(&s) {
                let text = match &s.editor().document().blocks[piece.block] {
                    Block::Paragraph(p) => p.text(),
                    Block::Verbatim(t) => t.clone(),
                };
                let there: String = text
                    .chars()
                    .skip(piece.offset)
                    .take(piece.text.chars().count())
                    .collect();
                assert_eq!(there, piece.text, "{columns} columns");
            }
        }
    }

    #[test]
    fn a_long_paragraph_fills_each_row_with_exactly_its_line() {
        let body = format!("{}\n", "plain *bold* 日本 ~struck~ `[a](b)` ".repeat(300));
        let mut s = session(&body, 31);
        for _ in 0..4 {
            let layout = s.layout();
            let text = s.editor().document().paragraph(0).unwrap().text();
            let chars: Vec<char> = text.chars().collect();
            for (row, segments) in rows(&s).iter().enumerate() {
                let shown: String = segments.iter().map(|p| p.text.as_str()).collect();
                let line = usize::try_from(s.top() + row as isize)
                    .ok()
                    .and_then(|line| layout.lines.get(line));
                let expected: String = match line {
                    Some(&Line::Text { start, end, .. }) => chars[start..end].iter().collect(),
                    _ => String::new(),
                };
                assert_eq!(shown, expected, "row {row}");
            }
            s.flip(crate::keys::Flip::Back);
        }
    }

    #[test]
    fn wide_graphemes_get_their_own_box() {
        let found: Vec<_> = pieces(&session("a日本b\n", 72))
            .into_iter()
            .map(|p| (p.offset, p.text, p.width))
            .collect();
        let expected = [
            (0, "a", None),
            (1, "日", Some(2)),
            (2, "本", Some(2)),
            (3, "b", None),
        ];
        assert_eq!(found, expected.map(|(o, t, w)| (o, t.to_owned(), w)));
    }

    #[test]
    fn a_preview_highlights_paragraphs_but_not_verbatim_blocks() {
        let mut s = session("zero\none\n>|# heading\ntwo\n", 72);
        s.apply(InputEvent::Esc);
        s.apply(InputEvent::Text("2p".into()));
        let found: Vec<_> = pieces(&s)
            .into_iter()
            .map(|p| (p.text, p.preview))
            .collect();
        let expected = [
            ("zero", false),
            ("one", true),
            ("# heading", false),
            ("two", true),
        ];
        assert_eq!(found, expected.map(|(t, p)| (t.to_owned(), p)));
    }

    #[test]
    fn the_carriage_line_is_the_last_row_with_text() {
        let rows = rows(&session("one\ntwo\n", 72));
        assert_eq!(rows.len(), 30);
        assert_eq!(rows[18][0].text, "one");
        assert_eq!(rows[20][0].text, "two");
        assert!(rows[21..].iter().all(Vec::is_empty));
    }
}
