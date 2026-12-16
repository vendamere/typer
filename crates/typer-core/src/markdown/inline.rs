//! Inline parsing and serialization of a paragraph.
//!
//! Supported: `**bold**`, `*italic*` (also `__bold__` and `_italic_` when reading), `~~strike~~`
//! and backslash escapes. Emphasis is matched with CommonMark's delimiter-run algorithm,
//! simplified so that flanking only looks at whitespace.
//!
//! Everything else that Markdown gives a meaning to becomes a verbatim token, kept byte-for-byte:
//! links, images, code spans, autolinks, inline HTML, entities, and stray delimiters that don't
//! pair up. The serializer escapes typed text so it can never be read back as any of these.
//! Whether an encoding really reads back as intended is checked in [`super::block`], which
//! picks among them.

use std::ops;

use crate::model::{HARD_BREAK, Paragraph, Run, RunKind, Style, push_text_char};

use super::block;

/// Characters that are always escaped in text.
const ALWAYS_ESCAPED: &[char] = &['\\', '*', '_', '~', '`', '[', ']'];

pub(crate) fn is_html_lead(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Bold,
    Italic,
    Struck,
}

impl Kind {
    fn of(self, style: Style) -> bool {
        match self {
            Kind::Bold => style.bold,
            Kind::Italic => style.italic,
            Kind::Struck => style.struck,
        }
    }
}

enum Item {
    Text(char),
    /// A construct: a link, code span, tag, entity or hard break.
    Token,
    /// A character Markdown gives a meaning to that doesn't form a construct here. (Stray
    /// delimiters are only known after matching, so they are `Delim`s.)
    Stray,
    Delim(usize),
}

/// A run of `*`, `_` or `~` characters. Closing matches use characters from the left (`lo`),
/// opening matches from the right (`hi`); whatever is left in between is a stray token.
#[cfg_attr(test, derive(Clone, Debug, PartialEq))]
struct Delim {
    ch: char,
    orig: usize,
    lo: usize,
    hi: usize,
    can_open: bool,
    can_close: bool,
    closes: Vec<Kind>,
    opens: Vec<Kind>,
}

impl Delim {
    fn remaining(&self) -> usize {
        self.hi - self.lo
    }
}

/// Splits `chars` into items, each with the chars it was read from.
fn lex(chars: &[char]) -> (Vec<(Item, &[char])>, Vec<Delim>) {
    let closing = closing_brackets(chars);
    let bracket_token_end = |chars: &[char], open| bracket_token_end(chars, &closing, open);
    let mut items = Vec::new();
    let mut delims = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let (item, len) = match c {
            '\\' => match next {
                Some(d) if d.is_ascii_punctuation() => (Item::Text(d), 2),
                Some('\n') => (Item::Token, 2),
                _ => (Item::Stray, 1),
            },
            '`' => {
                let k = run_len(chars, i);
                match code_span_end(chars, i + k, k) {
                    Some(end) => (Item::Token, end - i),
                    None => (Item::Stray, k),
                }
            }
            '*' | '_' | '~' => {
                let k = run_len(chars, i);
                let prev = i.checked_sub(1).map(|p| chars[p]);
                let next = chars.get(i + k).copied();
                let left_flanking = next.is_some_and(|n| !n.is_whitespace());
                let right_flanking = prev.is_some_and(|p| !p.is_whitespace());
                let (can_open, can_close) = if c == '_' {
                    (
                        left_flanking && !prev.is_some_and(char::is_alphanumeric),
                        right_flanking && !next.is_some_and(char::is_alphanumeric),
                    )
                } else {
                    (left_flanking, right_flanking)
                };
                let usable = c != '~' || k == 2;
                delims.push(Delim {
                    ch: c,
                    orig: k,
                    lo: 0,
                    hi: k,
                    can_open: can_open && usable,
                    can_close: can_close && usable,
                    closes: Vec::new(),
                    opens: Vec::new(),
                });
                (Item::Delim(delims.len() - 1), k)
            }
            '!' if next == Some('[') => match bracket_token_end(chars, i + 1) {
                Some(end) => (Item::Token, end - i),
                None => (Item::Text('!'), 1),
            },
            '[' => match bracket_token_end(chars, i) {
                Some(end) => (Item::Token, end - i),
                None => (Item::Stray, 1),
            },
            ']' => (Item::Stray, 1),
            '<' if next.is_some_and(is_html_lead) => {
                let close = chars[i + 1..]
                    .iter()
                    .position(|&c| c == '<' || c == '>')
                    .filter(|&k| chars[i + 1 + k] == '>');
                match close {
                    Some(k) => (Item::Token, k + 2),
                    None => (Item::Stray, 1),
                }
            }
            '&' => match entity_len(&chars[i..]) {
                Some(len) => (Item::Token, len),
                None => (Item::Text('&'), 1),
            },
            _ => (Item::Text(c), 1),
        };
        items.push((item, &chars[i..i + len]));
        i += len;
    }
    (items, delims)
}

pub(crate) fn parse(src: &str) -> Paragraph {
    let chars: Vec<char> = src.chars().collect();
    let (items, mut delims) = lex(&chars);
    match_delimiters(&mut delims);

    let mut depth = [0usize; 3];
    let style = |depth: &[usize; 3]| Style {
        bold: depth[Kind::Bold as usize] > 0,
        italic: depth[Kind::Italic as usize] > 0,
        struck: depth[Kind::Struck as usize] > 0,
    };
    let mut runs: Vec<Run> = Vec::new();
    for (item, source) in items {
        match item {
            Item::Text(c) => {
                // A soft line break reads as a space; typer wraps text itself.
                let c = if c == '\n' { ' ' } else { c };
                push_text_char(&mut runs, c, style(&depth));
            }
            Item::Token | Item::Stray => {
                let text: String = source.iter().collect();
                runs.push(Run::verbatim(text, style(&depth)));
            }
            Item::Delim(d) => {
                let d = &delims[d];
                for &kind in &d.closes {
                    depth[kind as usize] -= 1;
                }
                if d.remaining() > 0 {
                    let stray: String = std::iter::repeat_n(d.ch, d.remaining()).collect();
                    runs.push(Run::verbatim(stray, style(&depth)));
                }
                for &kind in &d.opens {
                    depth[kind as usize] += 1;
                }
            }
        }
    }
    Paragraph::from_runs(runs)
}

/// CommonMark's "process emphasis": each closer, left to right, takes the nearest opener before
/// it that it can pair with, and the delimiters between them can no longer open.
///
/// Linear, as in CommonMark: openers are kept on a stack, and once a search for one kind of
/// closer has failed, later closers of that kind don't search below that point again. (Whether
/// an opener suits a closer depends only on the closer's char, whether it can open, and its
/// length mod 3; and openers only ever lose that ability.)
fn match_delimiters(delims: &mut [Delim]) {
    // Delimiters that can still open, nearest last.
    let mut openers: Vec<usize> = Vec::new();
    // For each kind of closer, how far down the stack a search is still worth doing.
    let mut bottom = [[[0usize; 3]; 2]; 3];
    for c in 0..delims.len() {
        while delims[c].can_close && delims[c].remaining() > 0 {
            let closer = &delims[c];
            let ch = match closer.ch {
                '*' => 0,
                '_' => 1,
                _ => 2,
            };
            let floor = &mut bottom[ch][usize::from(closer.can_open)][closer.orig % 3];
            let found = (*floor..openers.len()).rev().find(|&k| {
                let o = &delims[openers[k]];
                o.ch == closer.ch && !violates_rule_of_three(o, closer)
            });
            let Some(k) = found else {
                *floor = openers.len();
                break;
            };
            let o = openers[k];
            let used =
                if closer.ch == '~' || (delims[o].remaining() >= 2 && closer.remaining() >= 2) {
                    2
                } else {
                    1
                };
            let kind = match (closer.ch, used) {
                ('~', _) => Kind::Struck,
                (_, 2) => Kind::Bold,
                _ => Kind::Italic,
            };
            delims[o].hi -= used;
            delims[o].opens.push(kind);
            delims[c].lo += used;
            delims[c].closes.push(kind);
            openers.truncate(if delims[o].remaining() > 0 { k + 1 } else { k });
            // A floor above the stack's new top would skip openers pushed later.
            for floor in bottom.iter_mut().flatten().flatten() {
                *floor = (*floor).min(openers.len());
            }
        }
        if delims[c].can_open && delims[c].remaining() > 0 {
            openers.push(c);
        }
    }
}

/// If either delimiter run can both open and close, the sum of their lengths must not be a
/// multiple of 3 unless both are.
fn violates_rule_of_three(opener: &Delim, closer: &Delim) -> bool {
    (opener.can_close || closer.can_open)
        && (opener.orig + closer.orig).is_multiple_of(3)
        && !(opener.orig.is_multiple_of(3) && closer.orig.is_multiple_of(3))
}

fn run_len(chars: &[char], i: usize) -> usize {
    chars[i..].iter().take_while(|&&c| c == chars[i]).count()
}

/// Finds the end of a code span whose opening backtick run (of length `k`) ends at `from`.
fn code_span_end(chars: &[char], from: usize, k: usize) -> Option<usize> {
    let mut j = from;
    while j < chars.len() {
        if chars[j] == '`' {
            let n = run_len(chars, j);
            if n == k {
                return Some(j + n);
            }
            j += n;
        } else {
            j += 1;
        }
    }
    None
}

/// Index of the bracket that closes the one at `open`, honouring nesting and escapes: what
/// [`closing_brackets`] finds for every bracket at once.
#[cfg(test)]
fn matching(chars: &[char], open: usize, (l, r): (char, char)) -> Option<usize> {
    let mut depth = 0;
    let mut j = open;
    while j < chars.len() {
        match chars[j] {
            '\\' => j += 1,
            c if c == l => depth += 1,
            c if c == r => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// For each `[` and `(`, the index of the bracket that closes it, honouring nesting and escapes, in
/// one pass. Brackets the lexer never starts at, because they are escaped, may differ.
fn closing_brackets(chars: &[char]) -> Vec<Option<usize>> {
    let mut closing = vec![None; chars.len()];
    let (mut squares, mut parens) = (Vec::new(), Vec::new());
    let mut j = 0;
    while j < chars.len() {
        match chars[j] {
            '\\' => j += 1,
            '[' => squares.push(j),
            '(' => parens.push(j),
            ']' => {
                if let Some(open) = squares.pop() {
                    closing[open] = Some(j);
                }
            }
            ')' => {
                if let Some(open) = parens.pop() {
                    closing[open] = Some(j);
                }
            }
            _ => {}
        }
        j += 1;
    }
    closing
}

/// End of a bracket token starting at `open` (`[...]`, optionally followed by `(...)` or
/// `[...]`): links, images, reference links, footnotes. `closing` is [`closing_brackets`].
fn bracket_token_end(chars: &[char], closing: &[Option<usize>], open: usize) -> Option<usize> {
    let close = closing[open]?;
    let tail = match chars.get(close + 1) {
        Some('(' | '[') => closing[close + 1],
        _ => None,
    };
    Some(tail.unwrap_or(close) + 1)
}

/// Length of an HTML entity or numeric character reference at the start of `chars`.
fn entity_len(chars: &[char]) -> Option<usize> {
    let body = |start: usize, max: usize, ok: fn(&char) -> bool| {
        let n = chars[start..]
            .iter()
            .take(max + 1)
            .take_while(|c| ok(c))
            .count();
        (n >= 1 && n <= max && chars.get(start + n) == Some(&';')).then_some(start + n + 1)
    };
    match chars.get(1..3) {
        Some(['#', 'x' | 'X']) => body(3, 6, char::is_ascii_hexdigit),
        Some(['#', _]) => body(2, 7, char::is_ascii_digit),
        Some([c, _]) if c.is_ascii_alphabetic() => body(1, 32, char::is_ascii_alphanumeric),
        _ => None,
    }
}

/// How style markers are written. Some combinations of overlapping spans are ambiguous with one
/// encoding but not another (`*a**b*****c**` reads back wrongly, `_a**b**_**c**` doesn't), so
/// [`super::block`] tries several and keeps the first that round-trips.
struct Encoding {
    bold: &'static str,
    italic: &'static str,
    /// The order in which kinds that start at the same place are opened.
    order: [Kind; 3],
}

impl Encoding {
    fn marker(&self, kind: Kind) -> &'static str {
        match kind {
            Kind::Bold => self.bold,
            Kind::Italic => self.italic,
            Kind::Struck => "~~",
        }
    }
}

fn encodings() -> impl Iterator<Item = Encoding> {
    use Kind::{Bold as B, Italic as I, Struck as S};
    let markers = [("**", "*"), ("**", "_"), ("__", "*"), ("__", "_")];
    let orders = [
        [S, B, I],
        [S, I, B],
        [B, S, I],
        [B, I, S],
        [I, S, B],
        [I, B, S],
    ];
    markers.into_iter().flat_map(move |(bold, italic)| {
        orders.into_iter().map(move |order| Encoding {
            bold,
            italic,
            order,
        })
    })
}

/// Each way of writing `paragraph`, most preferred first. Not all of them read back as it.
pub(crate) fn renderings(paragraph: &Paragraph) -> impl Iterator<Item = String> {
    encodings().map(|encoding| render(paragraph, &encoding))
}

/// A copy with stray markers as ordinary text (which is escaped when written); constructs stay
/// tokens.
pub(crate) fn with_strays_as_text(paragraph: &Paragraph) -> Paragraph {
    with_some_strays_as_text(paragraph, |_| true)
}

/// A copy with one stray marker as ordinary text: the one at char offset `at`, or else the
/// first after it, or else the last before it. `None` if there are no strays.
pub(crate) fn with_stray_as_text_near(paragraph: &Paragraph, at: usize) -> Option<Paragraph> {
    let mut strays = Vec::new();
    with_some_strays_as_text(paragraph, |range| {
        strays.push(range);
        false
    });
    let chosen = strays
        .iter()
        .find(|r| r.end > at)
        .or(strays.last())?
        .clone();
    Some(with_some_strays_as_text(paragraph, |range| range == chosen))
}

/// A copy with the stray markers for which `convert` (given their char range) is true as
/// ordinary text. Adjacent tokens are merged in the model, so each token is lexed again to tell
/// them apart.
fn with_some_strays_as_text(
    paragraph: &Paragraph,
    mut convert: impl FnMut(ops::Range<usize>) -> bool,
) -> Paragraph {
    let mut runs = Vec::new();
    let mut offset = 0;
    for run in paragraph.runs() {
        if run.kind == RunKind::Text || run.is_hard_break() {
            runs.push(run.clone());
            offset += run.text.chars().count();
            continue;
        }
        let chars: Vec<char> = run.text.chars().collect();
        // What stays a token is kept together, so that it reads as it did.
        let mut kept = String::new();
        for (item, source) in lex(&chars).0 {
            let range = offset..offset + source.len();
            offset = range.end;
            // The source, not the item: the text of an escape is only its second char.
            let source: String = source.iter().collect();
            let construct = matches!(item, Item::Token) && source != HARD_BREAK;
            if construct || !convert(range) {
                kept.push_str(&source);
            } else {
                push_token(&mut runs, std::mem::take(&mut kept), run.style);
                runs.push(Run::text(source.replace('\n', " "), run.style));
            }
        }
        push_token(&mut runs, kept, run.style);
    }
    Paragraph::from_runs(runs)
}

/// Pushes a token unless it is empty. (Split, so that it can't be taken for a hard break; the
/// model keeps it that way.)
fn push_token(runs: &mut Vec<Run>, text: String, style: Style) {
    if text == HARD_BREAK {
        runs.push(Run::verbatim("\\", style));
        runs.push(Run::verbatim("\n", style));
    } else if !text.is_empty() {
        runs.push(Run::verbatim(text, style));
    }
}

/// A copy with every token as ordinary text.
pub(crate) fn with_tokens_as_text(paragraph: &Paragraph) -> Paragraph {
    Paragraph::from_runs(paragraph.runs().iter().map(|run| match run.kind {
        RunKind::Verbatim if !run.is_hard_break() => {
            Run::text(run.text.replace('\n', " "), run.style)
        }
        _ => run.clone(),
    }))
}

fn render(paragraph: &Paragraph, encoding: &Encoding) -> String {
    let mut out = String::new();
    // Byte offsets of text characters that need escaping only in some contexts.
    let mut contextual = Vec::new();
    let mut open: Vec<Kind> = Vec::new();
    for run in paragraph.runs() {
        let style = run.style;
        // Whitespace never has a style of its own (see `model`), so markers that open here can
        // go after the run's leading whitespace, where they are followed by non-whitespace.
        let (lead, rest) = match run.kind {
            RunKind::Verbatim if run.is_hard_break() => (run.text.as_str(), ""),
            RunKind::Verbatim => ("", run.text.as_str()),
            RunKind::Text => run
                .text
                .split_at(run.text.len() - run.text.trim_start().len()),
        };
        let mut reopen = Vec::new();
        if let Some(k) = open.iter().position(|kind| !kind.of(style)) {
            reopen = open[k + 1..]
                .iter()
                .copied()
                .filter(|kind| kind.of(style))
                .collect();
            for kind in open.drain(k..).rev() {
                out.push_str(encoding.marker(kind));
            }
        }
        out.push_str(lead);
        for kind in reopen {
            out.push_str(encoding.marker(kind));
            open.push(kind);
        }
        for kind in encoding.order {
            if kind.of(style) && !open.contains(&kind) {
                out.push_str(encoding.marker(kind));
                open.push(kind);
            }
        }
        match run.kind {
            RunKind::Verbatim => out.push_str(rest),
            RunKind::Text => {
                for c in rest.chars() {
                    if ALWAYS_ESCAPED.contains(&c) {
                        out.push('\\');
                    } else if matches!(c, '<' | '&' | '!' | '(' | ':') {
                        contextual.push(out.len());
                    }
                    out.push(c);
                }
            }
        }
    }
    for kind in open.into_iter().rev() {
        out.push_str(encoding.marker(kind));
    }

    let newlines: Vec<usize> = out.match_indices('\n').map(|(i, _)| i).collect();
    // Where a bracket token would start: computed once, on first use.
    let mut brackets: Option<(Vec<usize>, Vec<Option<usize>>)> = None;
    // The line start and the colon of a link definition there, for the last line looked at.
    let mut definition: Option<(usize, Option<usize>)> = None;
    // Byte offsets to escape, decided right to left: a decision can depend on what is escaped
    // to its right (a `<` before an escaped `!` starts no tag), never on its left.
    let mut escapes: Vec<usize> = Vec::new();
    for &pos in contextual.iter().rev() {
        let rest = &out[pos..];
        let escape = match rest.as_bytes()[0] {
            b'<' => rest[1..].starts_with(is_html_lead) && escapes.last() != Some(&(pos + 1)),
            // An entity is at most 34 chars long.
            b'&' => entity_len(&rest.chars().take(36).collect::<Vec<_>>()).is_some(),
            b'!' => {
                rest[1..].starts_with('[') && {
                    let (starts, closing) = brackets.get_or_insert_with(|| {
                        let chars: Vec<char> = out.chars().collect();
                        (
                            out.char_indices().map(|(i, _)| i).collect(),
                            closing_brackets(&chars),
                        )
                    });
                    // Escapes added to the right are never brackets, so the match holds.
                    starts
                        .binary_search(&(pos + 1))
                        .is_ok_and(|open| closing[open].is_some())
                }
            }
            // After an unescaped `]`, a `(` would join a link.
            b'(' => out[..pos].strip_suffix(']').is_some_and(|before| {
                (before.len() - before.trim_end_matches('\\').len()) % 2 == 0
            }),
            // After a `]`, a `:` can make the line a link definition. Escaping it, rather than
            // the line's first char, leaves a token at the start of the line intact. (Escapes
            // added to the right of the colon don't change where the line's definition ends.)
            b':' if out[..pos].ends_with(']') => {
                let start = match newlines.partition_point(|&n| n < pos) {
                    0 => 0,
                    k => newlines[k - 1] + 1,
                };
                let colon = match definition {
                    Some((line, colon)) if line == start => colon,
                    _ => block::link_ref_def_colon(&out[start..]).map(|c| start + c),
                };
                definition = Some((start, colon));
                colon == Some(pos)
            }
            _ => false,
        };
        if escape {
            escapes.push(pos);
        }
    }
    escapes.reverse();
    let out = with_backslashes_at(&out, &escapes);
    let starts = block_starts_to_escape(&out);
    with_backslashes_at(&out, &starts)
}

/// `text` with a backslash inserted before each of the byte offsets in `at`, in ascending order.
fn with_backslashes_at(text: &str, at: &[usize]) -> String {
    let mut out = String::with_capacity(text.len() + at.len());
    let mut from = 0;
    for &pos in at {
        out.push_str(&text[from..pos]);
        out.push('\\');
        from = pos;
    }
    out.push_str(&text[from..]);
    out
}

/// Where to escape the start of each line that would otherwise be read as a block construct (a
/// heading, list item, quote, ...). Lines after the first only exist in paragraphs read from
/// files with soft line breaks.
fn block_starts_to_escape(out: &str) -> Vec<usize> {
    let mut inserts = Vec::new();
    let mut line_start = 0;
    for line in out.split('\n') {
        if block::is_block_line(line) {
            let (_, s) = block::split_indent(line);
            let indent = line.len() - s.len();
            let digits = s.bytes().take_while(u8::is_ascii_digit).count();
            if digits > 0 && matches!(s.as_bytes().get(digits), Some(b'.' | b')')) {
                inserts.push(line_start + indent + digits);
            } else if s.starts_with(|c: char| c.is_ascii_punctuation()) {
                inserts.push(line_start + indent);
            }
        }
        line_start += line.len() + 1;
    }
    inserts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `match_delimiters` as it was, searching every delimiter before each closer.
    fn full_search(delims: &mut [Delim]) {
        let mut active = vec![true; delims.len()];
        for c in 0..delims.len() {
            while delims[c].can_close && delims[c].remaining() > 0 {
                let closer = &delims[c];
                let opener = (0..c).rev().find(|&o| {
                    let o_ = &delims[o];
                    active[o]
                        && o_.ch == closer.ch
                        && o_.can_open
                        && o_.remaining() > 0
                        && !violates_rule_of_three(o_, closer)
                });
                let Some(o) = opener else { break };
                let used = if closer.ch == '~'
                    || (delims[o].remaining() >= 2 && closer.remaining() >= 2)
                {
                    2
                } else {
                    1
                };
                let kind = match (closer.ch, used) {
                    ('~', _) => Kind::Struck,
                    (_, 2) => Kind::Bold,
                    _ => Kind::Italic,
                };
                delims[o].hi -= used;
                delims[o].opens.push(kind);
                delims[c].lo += used;
                delims[c].closes.push(kind);
                active[o + 1..c].fill(false);
            }
        }
    }

    #[test]
    fn entities() {
        let len = |s: &str| entity_len(&s.chars().collect::<Vec<_>>());
        assert_eq!(len("&amp; x"), Some(5));
        assert_eq!(len("&#42;"), Some(5));
        assert_eq!(len("&#x2A;"), Some(6));
        assert_eq!(len("&#;"), None);
        assert_eq!(len("& amp;"), None);
        assert_eq!(len("&amp"), None);
        assert_eq!(len("&"), None);
    }

    proptest::proptest! {
        /// The stack and floors in `match_delimiters` change nothing: it pairs delimiters as a
        /// search of everything before each closer does.
        #[test]
        fn delimiters_match_as_a_full_search_would(src in "[a *_~.]{0,30}") {
            let chars: Vec<char> = src.chars().collect();
            let (_, mut fast) = lex(&chars);
            let mut slow = fast.clone();
            match_delimiters(&mut fast);
            full_search(&mut slow);
            proptest::prop_assert_eq!(fast, slow);
        }

        /// The lexer's one-pass bracket matching agrees with [`matching`] at every bracket that
        /// isn't escaped, which is wherever the lexer looks one up.
        #[test]
        fn closing_brackets_agree_with_matching(src in "[a\\\\\\[\\]()`<>&;!]{0,24}") {
            let chars: Vec<char> = src.chars().collect();
            let closing = closing_brackets(&chars);
            for (i, &c) in chars.iter().enumerate() {
                let backslashes = chars[..i].iter().rev().take_while(|&&c| c == '\\').count();
                let pair = match c {
                    '[' => ('[', ']'),
                    '(' => ('(', ')'),
                    _ => continue,
                };
                if backslashes % 2 == 0 {
                    proptest::prop_assert_eq!(closing[i], matching(&chars, i, pair), "at {}", i);
                }
            }
        }
    }

    #[test]
    fn bracket_tokens() {
        let end = |s: &str| {
            let chars: Vec<char> = s.chars().collect();
            bracket_token_end(&chars, &closing_brackets(&chars), 0)
        };
        assert_eq!(end("[a](b) c"), Some(6));
        assert_eq!(end("[a [b]](c(d)) e"), Some(13));
        assert_eq!(end("[a][ref] x"), Some(8));
        assert_eq!(end("[a] (b)"), Some(3));
        assert_eq!(end("[a\\]"), None);
    }
}
