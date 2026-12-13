//! Strike motions: computing the range a strike command covers.

use crate::model::{Document, Paragraph, Pos, Range, Unit, all_struck};

/// The motion key of a strike command (`Esc [count] motion`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// `c`: grapheme clusters.
    Char,
    /// `w`: whitespace-delimited words.
    Word,
    /// `s`: sentences.
    Sentence,
    /// `p`: paragraphs.
    Paragraph,
}

impl Motion {
    pub fn from_key(key: char) -> Option<Motion> {
        match key {
            'c' => Some(Motion::Char),
            'w' => Some(Motion::Word),
            's' => Some(Motion::Sentence),
            'p' => Some(Motion::Paragraph),
            _ => None,
        }
    }
}

/// The range struck by `count` of `motion`, measured back from the end of the document (the
/// cursor). The last block must be a paragraph. Returns `None` if there is nothing to strike.
///
/// With `skips_struck`, fully struck units, words, sentences and paragraphs are not counted.
pub(crate) fn range(
    doc: &Document,
    motion: Motion,
    count: usize,
    skips_struck: bool,
) -> Option<Range> {
    let cursor_block = doc.blocks.len().checked_sub(1)?;
    let current = doc.paragraph(cursor_block)?;
    let end = Pos::new(cursor_block, current.len());
    let units = current.units();
    let at_unit = |i: usize| Pos::new(cursor_block, units[i].start);
    let start = match motion {
        Motion::Char => at_unit(char_start(&units, count, skips_struck)?),
        Motion::Word => at_unit(word_start(&units, count, skips_struck)?),
        Motion::Sentence => at_unit(sentence_start(current, &units, count, skips_struck)?),
        Motion::Paragraph => Pos::new(paragraph_start(doc, count, skips_struck)?, 0),
    };
    Some(Range::new(start, end))
}

/// Index of the first unit of the range. Trailing whitespace (and with `skips_struck`, trailing
/// struck text) is skipped first, so `Esc c` after `word ` strikes the `d`.
fn char_start(units: &[Unit], count: usize, skips_struck: bool) -> Option<usize> {
    units
        .iter()
        .enumerate()
        .rev()
        .skip_while(|(_, u)| u.ws || (skips_struck && u.struck))
        .filter(|(_, u)| !(skips_struck && u.struck))
        .take(count)
        .last()
        .map(|(i, _)| i)
}

fn word_start(units: &[Unit], count: usize, skips_struck: bool) -> Option<usize> {
    let mut i = units.len();
    let mut found = 0;
    let mut start = None;
    while found < count {
        while i > 0 && units[i - 1].ws {
            i -= 1;
        }
        if i == 0 {
            break;
        }
        let end = i;
        while i > 0 && !units[i - 1].ws {
            i -= 1;
        }
        if skips_struck && all_struck(&units[i..end]) {
            continue;
        }
        found += 1;
        start = Some(i);
    }
    start
}

fn sentence_start(
    paragraph: &Paragraph,
    units: &[Unit],
    count: usize,
    skips_struck: bool,
) -> Option<usize> {
    let chars: Vec<char> = paragraph.text().chars().collect();
    let ends_sentence = |u: &Unit| matches!(chars[u.end - 1], '.' | '!' | '?');
    let is_closer = |u: &Unit| {
        u.end - u.start == 1 && matches!(chars[u.start], '"' | '\'' | ')' | ']' | '”' | '’' | '»')
    };
    // A sentence starts at the first non-whitespace unit, and at any non-whitespace unit that
    // follows whitespace after `.`, `!` or `?` (optionally followed by closing quotes).
    let first = units.iter().position(|u| !u.ws)?;
    let starts_sentence = |j: usize| {
        if j == first {
            return true;
        }
        if units[j].ws || !units[j - 1].ws {
            return false;
        }
        let mut k = j;
        while k > 0 && units[k - 1].ws {
            k -= 1;
        }
        while k > 0 && is_closer(&units[k - 1]) {
            k -= 1;
        }
        k > 0 && ends_sentence(&units[k - 1])
    };

    let mut end = units.len();
    let mut found = 0;
    let mut start = None;
    while found < count {
        while end > 0 && units[end - 1].ws {
            end -= 1;
        }
        if end == 0 {
            break;
        }
        let s = (first..end)
            .rev()
            .find(|&j| starts_sentence(j))
            .unwrap_or(first);
        if !(skips_struck && all_struck(&units[s..end])) {
            found += 1;
            start = Some(s);
        }
        end = s;
    }
    start
}

/// Block index of the first paragraph struck by `count` paragraphs. Empty paragraphs and
/// verbatim blocks are skipped and not counted.
fn paragraph_start(doc: &Document, count: usize, skips_struck: bool) -> Option<usize> {
    doc.blocks
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(i, block)| Some((i, block.as_paragraph()?)))
        .filter(|(_, p)| !p.is_empty() && !(skips_struck && p.is_fully_struck()))
        .take(count)
        .last()
        .map(|(i, _)| i)
}
