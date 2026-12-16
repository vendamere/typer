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
    // The editor adds an empty paragraph to type into after a final verbatim block. After one
    // left open it isn't content: exported, it would either close the block, changing an
    // untouched import, or be swallowed, growing the block on every save.
    if let [before @ .., Block::Paragraph(last)] = blocks
        && last.is_empty()
        && let Some(Block::Verbatim(text)) = before.last()
        && matches!(left_open(text), Open::Yes(_))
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
    // As text it is escaped and reads the same. (Before this, `write_paragraph` tries changing
    // only the strays that collide.)
    inline::with_strays_as_text,
    // Bold and italic that cross inside a word can't always be written as Markdown emphasis.
    // Made uniform within each word, their boundaries fall at whitespace.
    Paragraph::with_uniform_word_styles,
    |p| inline::with_strays_as_text(p).with_uniform_word_styles(),
    // Only token combinations from editing imports or files get further. A hard break gives way
    // first (one with nothing after it would end the paragraph, say), then constructs: as text,
    // they are escaped.
    |p| without_breaks(&inline::with_strays_as_text(p).with_uniform_word_styles()),
    |p| inline::with_tokens_as_text(p).with_uniform_word_styles(),
    |p| without_breaks(&inline::with_tokens_as_text(p).with_uniform_word_styles()),
    // Dropping emphasis is never needed: 11 million random paragraphs never got past the
    // fallbacks above. Once strays are text, every token is a construct, and its first and last
    // chars always let emphasis markers next to it open and close. Once tokens are text, emphasis
    // uniform per word can always be written. `each_fallback_is_needed` covers each step above.
];

/// The plainest form of a paragraph: no tokens, emphasis or hard breaks. Only if this is all
/// whitespace can nothing be written.
fn plainest(paragraph: &Paragraph) -> Paragraph {
    without_emphasis(&without_breaks(&inline::with_tokens_as_text(paragraph)))
}

/// How many stray markers `write_paragraph` changes one at a time before changing them all.
const MAX_COLLIDING_STRAYS: usize = 4;

/// Writes a non-empty paragraph as Markdown. Returns what that reads back as, and the Markdown.
fn write_paragraph(paragraph: &Paragraph) -> (Paragraph, String) {
    write_paragraph_via(paragraph).0
}

/// How [`write_paragraph`] wrote a paragraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Via {
    /// After changing only the stray markers that collide.
    CollidingStrays,
    /// With this entry of [`FALLBACKS`].
    Fallback(usize),
    /// As an empty paragraph: it is only whitespace that Markdown can't hold.
    Empty,
    /// Unchecked: nothing could be written.
    Unchecked,
}

/// [`write_paragraph`], also returning how it wrote the paragraph.
fn write_paragraph_via(paragraph: &Paragraph) -> ((Paragraph, String), Via) {
    let mut tried: Vec<Paragraph> = Vec::new();
    for (i, fallback) in FALLBACKS.iter().enumerate() {
        let candidate = fallback(paragraph);
        if tried.contains(&candidate) {
            continue; // Already failed.
        }
        match attempt(&candidate) {
            Attempt::Written(written) => return (written, Via::Fallback(i)),
            Attempt::Failed(read) => {
                if i == 0
                    && let Some(read) = read
                    && let Some(written) = with_colliding_strays_as_text(paragraph, read)
                {
                    return (written, Via::CollidingStrays);
                }
            }
        }
        tried.push(candidate);
    }
    // Nothing reads back only when Markdown can't hold the paragraph's whitespace (a paragraph of
    // a single space, or of hard breaks). Its text is whitespace, so it is an empty paragraph.
    let plainest = plainest(paragraph);
    if plainest.units().iter().all(|u| u.ws) {
        return ((Paragraph::new(), EMPTY_PARAGRAPH.to_owned()), Via::Empty);
    }
    // Never seen: the plainest form, unchecked, rather than lose the text.
    debug_assert!(false, "no way to write {paragraph:?}");
    let markdown = inline::renderings(&indent_to_write(&plainest))
        .next()
        .unwrap_or_default();
    ((plainest, markdown), Via::Unchecked)
}

enum Attempt {
    /// What the Markdown reads back as, and the Markdown.
    Written((Paragraph, String)),
    /// The candidate couldn't be written. Holds what the preferred encoding reads back as, if it
    /// is read as a paragraph at all.
    Failed(Option<Paragraph>),
}

/// Tries each encoding of `candidate` until one reads back as it.
fn attempt(candidate: &Paragraph) -> Attempt {
    // Leading whitespace is written as no-break spaces, and read back as spaces.
    let written = indent_to_write(candidate);
    let expected = indent_as_read(&written);
    let mut preferred = None;
    // Encodings often give the same Markdown (with no italic, its marker makes no difference).
    let mut seen = std::collections::HashSet::new();
    for markdown in inline::renderings(&written) {
        if !seen.insert(markdown.clone()) {
            continue;
        }
        let read = read_back(&markdown);
        if read.as_ref() == Some(&*expected) {
            return Attempt::Written((expected.into_owned(), markdown));
        }
        preferred.get_or_insert(read);
    }
    Attempt::Failed(preferred.flatten())
}

/// What `markdown`, as a chunk of a file, is imported as, if that is a paragraph.
fn read_back(markdown: &str) -> Option<Paragraph> {
    let lines: Vec<&str> = markdown.split('\n').collect();
    // It could come after a verbatim block, which it would continue if indented.
    let paragraph = !lines.iter().any(|line| is_blank(line)) && !is_verbatim_chunk(&lines, true);
    paragraph.then(|| import_paragraph(&lines))
}

/// Makes text of only the stray markers that collide, one at a time: each time, the one where
/// the paragraph as written first reads back differently. `read` is how it reads back as it is.
fn with_colliding_strays_as_text(
    paragraph: &Paragraph,
    mut read: Paragraph,
) -> Option<(Paragraph, String)> {
    let mut candidate = paragraph.clone();
    for _ in 0..MAX_COLLIDING_STRAYS {
        let expected = indent_as_read(&indent_to_write(&candidate)).into_owned();
        let at = first_difference(&expected, &read)?;
        candidate = inline::with_stray_as_text_near(&candidate, at)?;
        match attempt(&candidate) {
            Attempt::Written(written) => return Some(written),
            Attempt::Failed(Some(again)) => read = again,
            Attempt::Failed(None) => return None,
        }
    }
    None
}

/// The first char offset at which two paragraphs differ in text, style or kind.
fn first_difference(a: &Paragraph, b: &Paragraph) -> Option<usize> {
    let chars = |p: &Paragraph| -> Vec<(char, Style, RunKind)> {
        p.runs()
            .iter()
            .flat_map(|run| run.text.chars().map(|c| (c, run.style, run.kind)))
            .collect()
    };
    let (a, b) = (chars(a), chars(b));
    a.iter()
        .zip(&b)
        .position(|(x, y)| x != y)
        .or((a.len() != b.len()).then(|| a.len().min(b.len())))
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
    /// It is never closed. Holds the line that would close it, unless renderers disagree about
    /// what it is.
    Unclosed(Option<String>),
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
        (close, Some(ch.to_string().repeat(len)))
    } else if let Some(html) = raw_html_block(s) {
        // The end marker may overlap the opener: `<!-->` and `<?>` are complete.
        let lines = std::iter::once(s).chain(rest.iter().copied());
        let Some((k, agreed)) = lines
            .enumerate()
            .find_map(|(k, line)| Some((k, html.ending(line)?)))
        else {
            return Span::Unclosed(html.closer.map(str::to_owned));
        };
        // Where only some renderers end it, read it as open, and never close it.
        if !agreed && html.closer.is_some() {
            return Span::Unclosed(None);
        }
        return Span::Ends(i + k + 1);
    } else {
        return Span::Ends(i + 1);
    };
    match close {
        Some(k) => Span::Ends(i + k + 2),
        None => Span::Unclosed(closer),
    }
}

/// Whether a verbatim block leaves a fence or raw HTML block open, as import reads it.
enum Open {
    No,
    /// Holds the line that closes it, if it is certainly open and that line is known.
    Yes(Option<String>),
}

/// Reads a verbatim block for what it leaves open.
///
/// Import doesn't track containers, so a closer is only given for an opener at the margin that
/// starts its chunk: anywhere else it may be inside a list item or HTML block, whose end would
/// also end it (or it may not be an opener at all). After a blank line, a line indented less
/// than any list item's content (which starts 2 columns in, at least) is inside neither.
fn left_open(text: &str) -> Open {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut i = 0;
    while i < lines.len() {
        match span(&lines, i) {
            Span::Ends(next) => i = next,
            Span::Unclosed(closer) => {
                let certain = split_indent(lines[i]).0 < 2 && (i == 0 || is_blank(lines[i - 1]));
                return Open::Yes(closer.filter(|_| certain));
            }
        }
    }
    Open::No
}

/// The line that closes what a verbatim block leaves open, if it is certainly open.
fn missing_closer(text: &str) -> Option<String> {
    match left_open(text) {
        Open::Yes(closer) => closer,
        Open::No => None,
    }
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

fn is_link_ref_def(s: &str) -> bool {
    link_ref_def_colon(s).is_some()
}

/// If `s` starts like a link reference definition (`[label]:`), the byte index of the colon. The
/// label holds some non-whitespace and no unescaped bracket.
pub(crate) fn link_ref_def_colon(s: &str) -> Option<usize> {
    let rest = s.strip_prefix('[')?;
    let mut escaped = false;
    for (i, c) in rest.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' | '\n' => return None,
            ']' => {
                let labelled = !rest[..i].trim().is_empty();
                return (labelled && rest[i + 1..].starts_with(':')).then_some(i + 2);
            }
            _ => {}
        }
    }
    None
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

/// A raw HTML block that may contain blank lines (CommonMark types 1–5).
struct RawHtml {
    /// A line holding any of these (lowercase) ends the block.
    ends: &'static [&'static str],
    /// The line export adds to close it, unless renderers disagree about what the opener is.
    closer: Option<&'static str>,
}

impl RawHtml {
    /// If `line` ends the block, whether all renderers agree that it does: cmark-gfm doesn't end
    /// one at `</textarea>`.
    fn ending(&self, line: &str) -> Option<bool> {
        let line = line.to_ascii_lowercase();
        let mut found = self.ends.iter().filter(|end| line.contains(**end));
        let first = found.next()?;
        Some(*first != "</textarea>" || found.next().is_some())
    }
}

/// If `s` opens a raw HTML block that may contain blank lines, what ends it.
///
/// Where CommonMark versions differ, import still reads the block, but export never closes it:
/// cmark-gfm (GitHub, CommonMark 0.29) doesn't read `<textarea` as such a block, or `<!`
/// followed by a lowercase letter. It also doesn't end a type-1 block at `</textarea>`, so a
/// block that ends only there is never closed either (see [`span`]).
fn raw_html_block(s: &str) -> Option<RawHtml> {
    const TYPE_1_ENDS: &[&str] = &["</script>", "</pre>", "</style>", "</textarea>"];
    for (tag, closer) in [
        ("<script", Some("</script>")),
        ("<pre", Some("</pre>")),
        ("<style", Some("</style>")),
        ("<textarea", None),
    ] {
        if s.get(..tag.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(tag))
            && (ends_marker(s, tag.len()) || s[tag.len()..].starts_with('>'))
        {
            // The end tag needn't match the start tag.
            return Some(RawHtml {
                ends: TYPE_1_ENDS,
                closer,
            });
        }
    }
    let (ends, closer): (&'static [&'static str], _) = if s.starts_with("<!--") {
        (&["-->"], Some("-->"))
    } else if s.starts_with("<![CDATA[") {
        (&["]]>"], Some("]]>"))
    } else if s.starts_with("<?") {
        (&["?>"], Some("?>"))
    } else if let Some(c) = s.strip_prefix("<!").and_then(|r| r.chars().next())
        && c.is_ascii_alphabetic()
    {
        (&[">"], c.is_ascii_uppercase().then_some(">"))
    } else {
        return None;
    };
    Some(RawHtml { ends, closer })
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

    #[test]
    fn recognizes_link_definitions() {
        for (line, colon) in [
            ("[ref]: url", Some(5)),
            ("[^1]: note", Some(4)),
            ("[a\\]b]: url", Some(6)),
            ("[Docs](u) [l]: x", None),
            ("[a [b]]: url", None),
            ("[]: url", None),
            ("[ ]: url", None),
            ("[a] : url", None),
            ("[a\n]: url", None),
        ] {
            assert_eq!(link_ref_def_colon(line), colon, "{line:?}");
        }
    }

    /// The smallest paragraphs (found by a random search) that need each way of writing one. If
    /// a fallback is taken out, or moved, a case fails.
    #[test]
    fn each_fallback_is_needed() {
        let style = |bold, italic, struck| Style {
            bold,
            italic,
            struck,
        };
        let plain = Style::PLAIN;
        let token = Run::verbatim;
        let hard_break = || Run::verbatim("\\\n", plain);
        let cases: Vec<(Vec<Run>, Via, &str)> = vec![
            (
                vec![Run::text("_", style(false, true, true))],
                Via::Fallback(0),
                "~~*\\_*~~",
            ),
            // Written as it is, `*-*` reads back as text, not a token: that stray is made text.
            (
                vec![token("-", style(false, true, false))],
                Via::CollidingStrays,
                "*-*",
            ),
            (vec![token(")\n", plain)], Via::Fallback(1), ") "),
            (
                vec![
                    token("<a>*", plain),
                    Run::text("\\", style(false, true, true)),
                ],
                Via::Fallback(2),
                "_<a>*~~\\\\~~_",
            ),
            (
                vec![
                    token("<!>~", plain),
                    Run::text("]", style(false, false, true)),
                    Run::text("#", style(true, false, true)),
                ],
                Via::Fallback(3),
                "**<!>\\~~~\\]#~~**",
            ),
            (
                vec![token("`", style(true, true, false)), hard_break()],
                Via::Fallback(4),
                "***\\`*** ",
            ),
            // `<!>` at the start of a line opens an HTML block, and a token can't be escaped.
            (vec![token("<!>", plain)], Via::Fallback(5), "\\<!>"),
            (
                vec![token("<!>", plain), hard_break()],
                Via::Fallback(6),
                "\\<!> ",
            ),
            (vec![token("\n", plain)], Via::Empty, "\u{a0}"),
        ];
        for (runs, via, markdown) in cases {
            let p = Paragraph::from_runs(runs);
            let ((_, written), how) = write_paragraph_via(&p);
            assert_eq!((how, written.as_str()), (via, markdown), "{p:?}");
        }
    }
}
