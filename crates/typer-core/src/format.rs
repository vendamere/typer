//! typer's native file format (`.typer`): plain text, exact for every document.
//!
//! ```text
//! typer 1
//!     Chapter 1
//!
//! The rain had stopped by the time she *reached* the station.
//! The platform was ~shining~ gleaming under the _lamps_.
//! See `[the docs](https://example.com)` for more.
//! >|# A heading imported from Markdown
//! >|- and a list
//! ```
//!
//! - The first line is the header, `typer 1`.
//! - Every following line is one block (`\n` or `\r\n` ends a line; any other `\r` is read as a
//!   space in text and a line break in Markdown source). Spaces are stored exactly as typed; an
//!   empty line is an empty paragraph.
//! - In a paragraph, `*`, `_` and `~` toggle bold, italic and strike-through. Toggles can overlap
//!   freely (`*a _b* c_`), and all styles end at the end of the line.
//! - `` `...` `` is an inline verbatim token (imported Markdown typer doesn't support, such as a
//!   link). Inside it, `` \` ``, `\\` and `\n` (a line break) are escaped.
//! - `\` escapes a literal `\`, `*`, `_`, `~` or `` ` ``, and a `>` at the start of a paragraph
//!   (`\>|`). Any other backslash is literal.
//! - Lines starting with `>|` are a read-only verbatim block, holding the rest of the line as
//!   Markdown source. Consecutive `>|` lines form one block.

use std::fmt;

use crate::model::{Block, Document, Paragraph, Run, RunKind, Style, push_text_char};

/// The first line of every file.
pub const HEADER: &str = "typer 1";

/// The file extension, without the dot.
pub const EXTENSION: &str = "typer";

const VERBATIM_PREFIX: &str = ">|";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatError {
    /// The file doesn't start with a `typer <version>` header.
    NotATyperFile,
    /// The file was written by a newer version of typer.
    UnsupportedVersion(String),
    /// Its lines end with a carriage return alone (as on classic Mac OS), which typer never
    /// writes. Read as one line, the whole document would be lost.
    CarriageReturnLineEndings,
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormatError::NotATyperFile => write!(f, "not a typer file (missing `{HEADER}` header)"),
            FormatError::UnsupportedVersion(v) => write!(f, "unsupported typer file version {v}"),
            FormatError::CarriageReturnLineEndings => {
                write!(
                    f,
                    "lines end with a carriage return alone; typer files use `\\n`"
                )
            }
        }
    }
}

impl std::error::Error for FormatError {}

pub fn parse(src: &str) -> Result<Document, FormatError> {
    // Only `\n` and `\r\n` end a line. Any other carriage return stays within its block (as a
    // space in text, a line ending in Markdown source), so it can't split a line's styles or
    // tokens, or turn the rest of a verbatim line into a paragraph.
    let src = src.replace("\r\n", "\n");
    let (header, body) = src.split_once('\n').unwrap_or((&src, ""));
    // A carriage return can only end the header in a file with no other line endings.
    let (header, rest_of_line) = header.split_once('\r').unwrap_or((header, ""));
    match header.strip_prefix("typer ") {
        Some("1") if !rest_of_line.is_empty() && body.is_empty() => {
            return Err(FormatError::CarriageReturnLineEndings);
        }
        Some("1") => {}
        Some(version) => return Err(FormatError::UnsupportedVersion(version.to_owned())),
        None => return Err(FormatError::NotATyperFile),
    }

    let mut blocks = Vec::new();
    for line in body.split_terminator('\n') {
        match (line.strip_prefix(VERBATIM_PREFIX), blocks.last_mut()) {
            (Some(content), Some(Block::Verbatim(text))) => {
                text.push('\n');
                text.push_str(&content.replace('\r', "\n"));
            }
            (Some(content), _) => blocks.push(Block::Verbatim(content.replace('\r', "\n"))),
            (None, _) => blocks.push(Block::Paragraph(parse_paragraph(line))),
        }
    }
    Ok(Document { blocks })
}

/// Serializes a document. Adjacent verbatim blocks are written as one.
pub fn serialize(doc: &Document) -> String {
    let mut out = format!("{HEADER}\n");
    for block in &doc.blocks {
        match block {
            Block::Paragraph(p) => write_paragraph(&mut out, p),
            Block::Verbatim(text) => {
                for line in text.split('\n') {
                    out.push_str(VERBATIM_PREFIX);
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
    }
    out
}

fn parse_paragraph(line: &str) -> Paragraph {
    let mut runs: Vec<Run> = Vec::new();
    let mut style = Style::PLAIN;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let escaped = chars.next_if(|c| matches!(c, '\\' | '*' | '_' | '~' | '`' | '>'));
                push_text_char(&mut runs, escaped.unwrap_or('\\'), style);
            }
            '*' => style.bold = !style.bold,
            '_' => style.italic = !style.italic,
            '~' => style.struck = !style.struck,
            '`' => {
                let mut token = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '`' => break,
                        '\\' => {
                            token.push(match chars.next_if(|c| matches!(c, '`' | '\\' | 'n')) {
                                Some('n') => '\n',
                                Some(escaped) => escaped,
                                None => '\\',
                            })
                        }
                        c => token.push(c),
                    }
                }
                runs.push(Run::verbatim(token, style));
            }
            c => push_text_char(&mut runs, c, style),
        }
    }
    Paragraph::from_runs(runs)
}

fn write_paragraph(out: &mut String, paragraph: &Paragraph) {
    let line_start = out.len();
    let mut current = Style::PLAIN;
    for run in paragraph.runs() {
        write_toggles(out, current, run.style);
        current = run.style;
        match run.kind {
            RunKind::Text => {
                for c in run.text.chars() {
                    if matches!(c, '\\' | '*' | '_' | '~' | '`') {
                        out.push('\\');
                    }
                    out.push(c);
                }
            }
            RunKind::Verbatim => {
                out.push('`');
                for c in run.text.chars() {
                    match c {
                        '\\' => out.push_str("\\\\"),
                        '`' => out.push_str("\\`"),
                        '\n' => out.push_str("\\n"),
                        c => out.push(c),
                    }
                }
                out.push('`');
            }
        }
    }
    write_toggles(out, current, Style::PLAIN);
    if out[line_start..].starts_with(VERBATIM_PREFIX) {
        out.insert(line_start, '\\');
    }
    out.push('\n');
}

/// Writes the toggles that turn `from` into `to`: styles that end first, then styles that start.
fn write_toggles(out: &mut String, from: Style, to: Style) {
    let flags = [
        (from.struck, to.struck, '~'),
        (from.bold, to.bold, '*'),
        (from.italic, to.italic, '_'),
    ];
    for &(was, is, marker) in flags.iter().rev() {
        if was && !is {
            out.push(marker);
        }
    }
    for &(was, is, marker) in &flags {
        if !was && is {
            out.push(marker);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_files_without_a_header() {
        assert_eq!(parse(""), Err(FormatError::NotATyperFile));
        assert_eq!(parse("# Markdown\n"), Err(FormatError::NotATyperFile));
        assert_eq!(
            parse("typer 2\nfrom the future\n"),
            Err(FormatError::UnsupportedVersion("2".into()))
        );
    }

    #[test]
    fn lenient_reading_of_hand_edited_files() {
        let doc = parse("typer 1\r\nno final newline \\q *unclosed `token").unwrap();
        let bold = Style {
            bold: true,
            ..Style::PLAIN
        };
        assert_eq!(
            doc.blocks,
            [Block::Paragraph(Paragraph::from_runs([
                Run::text("no final newline \\q ", Style::PLAIN),
                Run::text("unclosed ", bold),
                Run::verbatim("token", bold),
            ]))]
        );
    }
}
