//! Block-level import and export: splitting a file into paragraphs and verbatim blocks.
//!
//! The file is split into chunks separated by blank lines (fenced code and raw HTML blocks may
//! contain blank lines). A chunk becomes a verbatim block if any of its lines starts a block
//! construct typer doesn't support; otherwise it is a paragraph.
//!
//! Import and export share [`write_paragraph`], which only gives output that it has read back.
//! When a paragraph can't be written exactly, it settles for the first of [`FALLBACKS`] that
//! can be. Import applies the same choice straight away, so what is imported always exports and
//! imports again unchanged.
//!
//! A fence or raw HTML block that is never closed runs to the end of the file. Export closes one
//! when something follows it, so that what was typed after it stays outside.

use std::borrow::Cow;

use crate::model::{Block, Document, Paragraph, Run, RunKind, Style};

use super::inline;

/// How an empty paragraph is exported: a line holding one no-break space. Markdown collapses
/// blank lines, but renderers show this as an empty paragraph, and import reads it back as one.
const EMPTY_PARAGRAPH: &str = "\u{a0}";
const NBSP: char = '\u{a0}';

pub(crate) fn import(src: &str) -> Document {
    let src = src.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = src.split('\n').collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if is_blank(lines[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < lines.len() && !is_blank(lines[i]) {
            i = skip_line(&lines, i);
        }
        let chunk = &lines[start..i];
        let after_verbatim = matches!(blocks.last(), Some(Block::Verbatim(_)));
        if is_verbatim_chunk(chunk, after_verbatim) {
            let text = chunk.join("\n");
            // Adjacent verbatim chunks become one block; exporting it gives the same bytes.
            match blocks.last_mut() {
                Some(Block::Verbatim(previous)) => {
                    previous.push_str("\n\n");
                    previous.push_str(&text);
                }
                _ => blocks.push(Block::Verbatim(text)),
            }
        } else {
            let read = import_paragraph(chunk);
            blocks.push(Block::Paragraph(if read.is_empty() {
                read
            } else {
                write_paragraph(&read).0
            }));
        }
    }
    if is_new_document(&blocks) {
        blocks.clear();
    }
    Document { blocks }
}

/// Whether import keeps this chunk as verbatim. An indented chunk right after a verbatim block
/// continues it (a list item's second paragraph, for example).
fn is_verbatim_chunk(chunk: &[&str], after_verbatim: bool) -> bool {
    (after_verbatim && chunk[0].starts_with([' ', '\t']))
        || chunk.iter().any(|line| is_block_line(line))
}

/// A lone empty paragraph is a new document, which exports as an empty file.
fn is_new_document(blocks: &[Block]) -> bool {
    matches!(blocks, [Block::Paragraph(p)] if p.is_empty())
}

/// Markdown ignores the indentation and line breaks of a paragraph's source lines; typer wraps
/// text itself, so soft line breaks become spaces. Leading no-break spaces (how export keeps
/// leading spaces) become spaces again, and a lone no-break space is an empty paragraph.
fn import_paragraph(chunk: &[&str]) -> Paragraph {
    let last = chunk.len() - 1;
    let lines: Vec<&str> = chunk
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let line = line.trim_start_matches([' ', '\t']);
            if i < last {
                line.trim_end_matches([' ', '\t'])
            } else {
                line
            }
        })
        .collect();
    let text = lines.join("\n");
    if text == EMPTY_PARAGRAPH {
        return Paragraph::new();
    }
    inline::parse(&map_lead(&text, &[NBSP], ' '))
}

pub(crate) fn export(doc: &Document) -> String {
    if is_new_document(&doc.blocks) {
        return String::new();
    }
    let mut blocks = &doc.blocks[..];
    // The editor adds an empty paragraph to type into after a final verbatim block. After an
    // unclosed one it isn't content: exporting it would close, and so change, an untouched import.
    if let [before @ .., Block::Paragraph(last)] = blocks
        && last.is_empty()
        && let Some(Block::Verbatim(text)) = before.last()
        && missing_closer(text).is_some()
    {
        blocks = before;
    }
    let mut out = String::new();
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            out.push_str("\n\n");
        }
        match block {
            Block::Paragraph(p) if p.is_empty() => out.push_str(EMPTY_PARAGRAPH),
            Block::Paragraph(p) => out.push_str(&write_paragraph(p).1),
            Block::Verbatim(text) => {
                out.push_str(text);
                if i + 1 < blocks.len()
                    && let Some(closer) = missing_closer(text)
                {
                    out.push('\n');
                    out.push_str(&closer);
                }
            }
        }
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// What a paragraph may be changed to when it can't be written exactly, in order of preference.
/// None changes its non-whitespace text or its strikes.
const FALLBACKS: &[fn(&Paragraph) -> Paragraph] = &[
    Paragraph::clone,
    // A stray marker can collide with an emphasis marker, or make the line look like a block.
    // As text it is escaped and reads the same.
    inline::with_strays_as_text,
    // Bold and italic that cross inside a word can't always be written as Markdown emphasis.
    // Made uniform within each word, their boundaries fall at whitespace.
    Paragraph::with_uniform_word_styles,
    |p| inline::with_strays_as_text(p).with_uniform_word_styles(),
    // Only token combinations from editing imports or files get further: keep constructs over
    // emphasis, and text and strikes over constructs.
    |p| without_emphasis(&inline::with_strays_as_text(p)),
    |p| inline::with_tokens_as_text(p).with_uniform_word_styles(),
    |p| without_emphasis(&inline::with_tokens_as_text(p)),
    // A hard break with nothing after it, say, would end the paragraph.
    |p| without_emphasis(&without_breaks(&inline::with_tokens_as_text(p))),
];

/// Writes a non-empty paragraph as Markdown. Returns what that reads back as, and the Markdown.
fn write_paragraph(paragraph: &Paragraph) -> (Paragraph, String) {
    let mut tried: Vec<Paragraph> = Vec::new();
    for fallback in FALLBACKS {
        let candidate = fallback(paragraph);
        if tried.contains(&candidate) {
            continue; // Already failed.
        }
        // Leading whitespace is written as no-break spaces, and read back as spaces.
        let written = indent_to_write(&candidate);
        let expected = indent_as_read(&written);
        if let Some(markdown) =
            inline::renderings(&written).find(|out| reads_back_as(out, &expected))
        {
            return (expected.into_owned(), markdown);
        }
        tried.push(candidate);
    }
    // What's left is whitespace Markdown can't hold (a paragraph of a single space, or of
    // whitespace tokens). The plainest form has no markers to be read as text.
    let plainest = FALLBACKS[FALLBACKS.len() - 1](paragraph);
    let markdown = inline::renderings(&indent_to_write(&plainest))
        .next()
        .unwrap_or_default();
    (plainest, markdown)
}

/// Whether `markdown`, as a chunk of a file, is imported as exactly this paragraph.
fn reads_back_as(markdown: &str, expected: &Paragraph) -> bool {
    let lines: Vec<&str> = markdown.split('\n').collect();
    // It could come after a verbatim block, which it would continue if indented.
    !lines.iter().any(|line| is_blank(line))
        && !is_verbatim_chunk(&lines, true)
        && import_paragraph(&lines) == *expected
}

/// A copy with hard breaks, which are whitespace, as spaces.
fn without_breaks(paragraph: &Paragraph) -> Paragraph {
    Paragraph::from_runs(paragraph.runs().iter().map(|run| match run.kind {
        RunKind::Verbatim if run.is_hard_break() => Run::text(" ", run.style),
        _ => run.clone(),
    }))
}

fn without_emphasis(paragraph: &Paragraph) -> Paragraph {
    Paragraph::from_runs(paragraph.runs().iter().map(|run| Run {
        style: Style {
            struck: run.style.struck,
            ..Style::PLAIN
        },
        ..run.clone()
    }))
}

/// Writes an indent that starts with a space or tab as no-break spaces. Markdown strips spaces
/// and tabs (and reads four spaces as a code block) but keeps no-break spaces, which look the
/// same in a plain-text editor.
fn indent_to_write(p: &Paragraph) -> Cow<'_, Paragraph> {
    let from: &[char] = match p.runs().first().and_then(|run| run.text.chars().next()) {
        Some(' ') => &[' ', NBSP],
        Some('\t') => &[' ', '\t', NBSP],
        _ => return Cow::Borrowed(p),
    };
    map_indent(p, from, NBSP)
}

/// How import reads back an indent as written: leading no-break spaces are spaces.
fn indent_as_read(written: &Paragraph) -> Cow<'_, Paragraph> {
    map_indent(written, &[NBSP], ' ')
}

/// Replaces each of the paragraph's leading chars that is one of `from` with `to`.
fn map_indent<'a>(p: &'a Paragraph, from: &[char], to: char) -> Cow<'a, Paragraph> {
    let Some(first) = p.runs().first().filter(|r| r.kind == RunKind::Text) else {
        return Cow::Borrowed(p);
    };
    let Cow::Owned(text) = map_lead(&first.text, from, to) else {
        return Cow::Borrowed(p);
    };
    let mut runs = p.runs().to_vec();
    runs[0].text = text;
    Cow::Owned(Paragraph::from_runs(runs))
}

/// Replaces each of the leading chars of `text` that is one of `from` with `to`.
fn map_lead<'a>(text: &'a str, from: &[char], to: char) -> Cow<'a, str> {
    let rest = text.trim_start_matches(from);
    let lead = &text[..text.len() - rest.len()];
    if lead.chars().all(|c| c == to) {
        return Cow::Borrowed(text);
    }
    let indent: String = lead.chars().map(|_| to).collect();
    Cow::Owned(format!("{indent}{rest}"))
}

/// Returns the index of the line after `lines[i]`, skipping over the rest of a fenced code
/// block or raw HTML block that the line opens.
fn skip_line(lines: &[&str], i: usize) -> usize {
    match span(lines, i) {
        Span::Ends(next) => next,
        // Runs to the end of the file, but not over trailing blank lines.
        Span::Unclosed(_) => {
            lines
                .iter()
                .rposition(|line| !is_blank(line))
                .map_or(i, |k| k.max(i))
                + 1
        }
    }
}

/// How far what starts on a line reaches.
enum Span {
    /// Up to this line index.
    Ends(usize),
    /// It is never closed. This line would close it.
    Unclosed(String),
}

fn span(lines: &[&str], i: usize) -> Span {
    let line = lines[i];
    let (indent, s) = split_indent(line);
    if indent >= 4 {
        return Span::Ends(i + 1);
    }
    let rest = &lines[i + 1..];
    let (close, closer) = if let Some((ch, len)) = fence_open(s) {
        let close = rest.iter().position(|line| is_fence_close(line, ch, len));
        // At the opener's indent, so it also closes a fence inside a list item.
        let margin = &line[..line.len() - s.len()];
        (close, format!("{margin}{}", ch.to_string().repeat(len)))
    } else if let Some((end, opener_len)) = raw_html_block(s) {
        if s[opener_len..].to_ascii_lowercase().contains(end) {
            return Span::Ends(i + 1);
        }
        let close = rest
            .iter()
            .position(|line| line.to_ascii_lowercase().contains(end));
        (close, end.to_owned())
    } else {
        return Span::Ends(i + 1);
    };
    match close {
        Some(k) => Span::Ends(i + k + 2),
        None => Span::Unclosed(closer),
    }
}

/// The line that would close what a verbatim block leaves open, reading it as import does.
fn missing_closer(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut i = 0;
    while i < lines.len() {
        match span(&lines, i) {
            Span::Ends(next) => i = next,
            Span::Unclosed(closer) => return Some(closer),
        }
    }
    None
}

pub(crate) fn is_blank(line: &str) -> bool {
    line.chars().all(|c| c == ' ' || c == '\t')
}

/// Splits off leading spaces and tabs, returning the indentation width (tabs advance to the
/// next multiple of 4) and the rest of the line.
pub(crate) fn split_indent(line: &str) -> (usize, &str) {
    let mut cols = 0;
    for (i, c) in line.char_indices() {
        match c {
            ' ' => cols += 1,
            '\t' => cols += 4 - cols % 4,
            _ => return (cols, &line[i..]),
        }
    }
    (cols, "")
}

/// True if the line starts a block construct typer doesn't support. Paragraph text typed in
/// typer must never look like this; the serializer escapes its first line to make sure.
pub(crate) fn is_block_line(line: &str) -> bool {
    if is_blank(line) {
        return false;
    }
    let (indent, s) = split_indent(line);
    indent >= 4
        || is_atx_heading(s)
        || s.starts_with('>')
        || fence_open(s).is_some()
        || is_thematic_break(s)
        || is_setext_underline(s)
        || is_bullet(s)
        || is_ordered(s)
        || is_html_start(s)
        || is_link_ref_def(s)
        || is_table_delimiter(s)
}

/// True if byte `n` of `s` is the end of the line, a space or a tab.
fn ends_marker(s: &str, n: usize) -> bool {
    matches!(s.as_bytes().get(n), None | Some(b' ' | b'\t'))
}

fn is_atx_heading(s: &str) -> bool {
    let n = s.bytes().take_while(|&b| b == b'#').count();
    (1..=6).contains(&n) && ends_marker(s, n)
}

fn is_thematic_break(s: &str) -> bool {
    let mut marker = None;
    let mut count = 0;
    for c in s.chars() {
        match c {
            ' ' | '\t' => {}
            '*' | '-' | '_' if marker.is_none_or(|m| m == c) => {
                marker = Some(c);
                count += 1;
            }
            _ => return false,
        }
    }
    count >= 3
}

fn is_setext_underline(s: &str) -> bool {
    let t = s.trim_end_matches([' ', '\t']);
    !t.is_empty() && (t.bytes().all(|b| b == b'=') || t.bytes().all(|b| b == b'-'))
}

fn is_bullet(s: &str) -> bool {
    matches!(s.as_bytes().first(), Some(b'-' | b'+' | b'*')) && ends_marker(s, 1)
}

fn is_ordered(s: &str) -> bool {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    (1..=9).contains(&n)
        && matches!(s.as_bytes().get(n), Some(b'.' | b')'))
        && ends_marker(s, n + 1)
}

fn is_html_start(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next() == Some('<') && chars.next().is_some_and(inline::is_html_lead)
}

pub(crate) fn is_link_ref_def(s: &str) -> bool {
    s.starts_with('[') && s.find("]:").is_some_and(|k| k > 1)
}

fn is_table_delimiter(s: &str) -> bool {
    s.contains('|')
        && s.contains('-')
        && s.chars().all(|c| matches!(c, '|' | ':' | '-' | ' ' | '\t'))
}

/// If `s` opens a fenced code block, returns the fence character and length.
fn fence_open(s: &str) -> Option<(char, usize)> {
    let ch = s.chars().next().filter(|&c| c == '`' || c == '~')?;
    let n = s.chars().take_while(|&c| c == ch).count();
    if n < 3 || (ch == '`' && s[n..].contains('`')) {
        return None;
    }
    Some((ch, n))
}

fn is_fence_close(line: &str, ch: char, len: usize) -> bool {
    let (indent, s) = split_indent(line);
    let n = s.chars().take_while(|&c| c == ch).count();
    indent < 4 && n >= len && is_blank(&s[n..])
}

/// If `s` opens a raw HTML block that may contain blank lines (CommonMark types 1–5), returns
/// the (lowercase) end marker and the length of the opener.
fn raw_html_block(s: &str) -> Option<(&'static str, usize)> {
    for (tag, end) in [
        ("<script", "</script>"),
        ("<pre", "</pre>"),
        ("<style", "</style>"),
        ("<textarea", "</textarea>"),
    ] {
        if s.get(..tag.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(tag))
            && (ends_marker(s, tag.len()) || s[tag.len()..].starts_with('>'))
        {
            return Some((end, tag.len()));
        }
    }
    if s.starts_with("<!--") {
        Some(("-->", 4))
    } else if s.starts_with("<![CDATA[") {
        Some(("]]>", 9))
    } else if s.starts_with("<?") {
        Some(("?>", 2))
    } else if s.starts_with("<!") && s[2..].starts_with(|c: char| c.is_ascii_alphabetic()) {
        Some((">", 2))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_block_lines() {
        for line in [
            "# Heading",
            "###",
            "> quote",
            "```rust",
            "~~~",
            "---",
            "* * *",
            "___",
            "===",
            "--",
            "- item",
            "-",
            "+ item",
            "* item",
            "1. item",
            "10) item",
            "<div>",
            "</p>",
            "<!-- comment",
            "[ref]: https://example.com",
            "|---|:--:|",
            "--- | ---",
            "    code",
            "\tcode",
            "   # indented heading",
        ] {
            assert!(is_block_line(line), "{line:?} should be a block line");
        }
    }

    #[test]
    fn recognizes_paragraph_lines() {
        for line in [
            "Hello",
            "#hashtag",
            "-5 degrees",
            "*emphasis*",
            "1.5 litres",
            "1234567890. too long for a list",
            "a | b",
            "< not a tag",
            "[link](url)",
            "\\# escaped",
            "1\\. escaped",
            "``` not a fence because ` appears in the info string `",
            "   three spaces",
        ] {
            assert!(!is_block_line(line), "{line:?} should be a paragraph line");
        }
    }

    #[test]
    fn fenced_code_and_raw_html_span_blank_lines() {
        let lines: Vec<&str> = "```\na\n\nb\n```\nafter".split('\n').collect();
        assert_eq!(skip_line(&lines, 0), 5);
        let lines: Vec<&str> = "<!-- a\n\nb -->\nafter".split('\n').collect();
        assert_eq!(skip_line(&lines, 0), 3);
        let lines: Vec<&str> = "<!-- one line -->\nafter".split('\n').collect();
        assert_eq!(skip_line(&lines, 0), 1);
        let lines: Vec<&str> = "```\nunclosed\n\nfence".split('\n').collect();
        assert_eq!(skip_line(&lines, 0), 4);
    }
}
