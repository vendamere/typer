//! The editor state machine. The UI turns keystrokes into [`InputEvent`]s; the editor applies
//! them to the document.
//!
//! The cursor is always at the end of the document, which always ends with a paragraph.

use crate::model::{Block, Document, Paragraph, Pos, Range, Style};
use crate::motion::{self, Motion};

/// The `strike.*` options from `typer.toml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StrikeConfig {
    /// Allow a count before the `p` motion. When false, `Esc 3p` strikes one paragraph.
    pub paragraph_count: bool,
    /// Counts skip already-struck text instead of measuring over all text.
    pub count_skips_struck: bool,
    /// A strike command touching more paragraphs than this is previewed and needs Enter.
    pub confirm_threshold: usize,
}

impl Default for StrikeConfig {
    fn default() -> StrikeConfig {
        StrikeConfig {
            paragraph_count: true,
            count_skips_struck: false,
            confirm_threshold: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputEvent {
    /// Printable text. In strike-command mode, digits and motion keys.
    Text(String),
    Enter,
    /// Backspace with no selection.
    Backspace,
    Esc,
    ToggleBold,
    ToggleItalic,
    /// Strike a mouse selection (Backspace, Delete or Enter pressed while text is selected).
    StrikeRange(Range),
    /// Alt+Backspace: the same as `Esc w`.
    StrikeWord,
    /// Cmd+Backspace: the same as `Esc p`.
    StrikeParagraph,
    /// Any other key. It does nothing except cancel a pending strike command.
    OtherKey,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Typing,
    /// After Esc. `count` is the count typed so far. `preview` is set when a strike is too
    /// large to apply immediately and is waiting for Enter (confirm) or Esc (cancel).
    StrikeCmd {
        count: Option<u32>,
        preview: Option<Range>,
    },
}

const MAX_COUNT: u32 = 9999;

#[derive(Clone, Debug)]
pub struct Editor {
    doc: Document,
    mode: Mode,
    /// The style of text typed next (bold and italic toggles; never struck).
    style: Style,
    config: StrikeConfig,
}

impl Editor {
    /// Starts editing `doc`, continuing at its end. If the document doesn't end with a
    /// paragraph, an empty one is added to type into.
    pub fn new(mut doc: Document, config: StrikeConfig) -> Editor {
        if !matches!(doc.blocks.last(), Some(Block::Paragraph(_))) {
            doc.blocks.push(Block::Paragraph(Paragraph::new()));
        }
        Editor {
            doc,
            mode: Mode::Typing,
            style: Style::PLAIN,
            config,
        }
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    pub fn mode(&self) -> &Mode {
        &self.mode
    }

    pub fn bold(&self) -> bool {
        self.style.bold
    }

    pub fn italic(&self) -> bool {
        self.style.italic
    }

    pub fn config(&self) -> StrikeConfig {
        self.config
    }

    /// The end of the document.
    pub fn cursor(&self) -> Pos {
        Pos::new(self.doc.blocks.len() - 1, self.current().len())
    }

    /// Applies an input event. Returns whether the document changed.
    pub fn handle(&mut self, event: InputEvent) -> bool {
        match std::mem::replace(&mut self.mode, Mode::Typing) {
            Mode::Typing => self.typing(event),
            // Enter confirms; any other key cancels.
            Mode::StrikeCmd {
                preview: Some(range),
                ..
            } => event == InputEvent::Enter && self.strike(range),
            Mode::StrikeCmd {
                count,
                preview: None,
            } => self.pending(count, event),
        }
    }

    fn typing(&mut self, event: InputEvent) -> bool {
        match event {
            InputEvent::Text(text) => self.type_text(&text),
            InputEvent::Enter => self.new_paragraph(),
            InputEvent::Backspace => self.backspace(),
            InputEvent::Esc => {
                self.mode = Mode::StrikeCmd {
                    count: None,
                    preview: None,
                };
                false
            }
            InputEvent::ToggleBold => {
                self.style.bold = !self.style.bold;
                false
            }
            InputEvent::ToggleItalic => {
                self.style.italic = !self.style.italic;
                false
            }
            InputEvent::StrikeRange(range) => self.strike(range),
            InputEvent::StrikeWord => self.strike_motion(Motion::Word, 1),
            InputEvent::StrikeParagraph => self.strike_motion(Motion::Paragraph, 1),
            InputEvent::OtherKey => false,
        }
    }

    /// A strike command is pending: digits extend the count, a motion key runs it, and any
    /// other key cancels it. A mouse-selection strike is still applied.
    fn pending(&mut self, mut count: Option<u32>, event: InputEvent) -> bool {
        match event {
            InputEvent::Text(text) => {
                for c in text.chars() {
                    if let Some(digit) = c.to_digit(10) {
                        count = Some((count.unwrap_or(0) * 10 + digit).min(MAX_COUNT));
                    } else {
                        return match Motion::from_key(c) {
                            Some(motion) => self.strike_motion(motion, count.unwrap_or(1).max(1)),
                            None => false,
                        };
                    }
                }
                self.mode = Mode::StrikeCmd {
                    count,
                    preview: None,
                };
                false
            }
            InputEvent::StrikeRange(range) => self.strike(range),
            _ => false,
        }
    }

    fn current(&self) -> &Paragraph {
        match self.doc.blocks.last() {
            Some(Block::Paragraph(p)) => p,
            _ => unreachable!("the document always ends with a paragraph"),
        }
    }

    fn current_mut(&mut self) -> &mut Paragraph {
        match self.doc.blocks.last_mut() {
            Some(Block::Paragraph(p)) => p,
            _ => unreachable!("the document always ends with a paragraph"),
        }
    }

    fn type_text(&mut self, text: &str) -> bool {
        // Control characters are dropped (Enter is a separate event).
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if text.is_empty() {
            return false;
        }
        let style = self.style;
        self.current_mut().push_text(&text, style);
        true
    }

    /// Starts a new paragraph. Empty paragraphs are allowed, to leave space.
    fn new_paragraph(&mut self) -> bool {
        self.doc.blocks.push(Block::Paragraph(Paragraph::new()));
        true
    }

    /// Strikes the previous unstruck character of the current paragraph, skipping whitespace.
    fn backspace(&mut self) -> bool {
        let units = self.current().units();
        let Some(unit) = units.iter().rev().find(|u| !u.ws && !u.struck) else {
            return false;
        };
        self.current_mut().strike(unit.start..unit.end)
    }

    fn strike_motion(&mut self, motion: Motion, count: u32) -> bool {
        let count = if motion == Motion::Paragraph && !self.config.paragraph_count {
            1
        } else {
            count
        };
        let Some(range) = motion::range(
            &self.doc,
            motion,
            count as usize,
            self.config.count_skips_struck,
        ) else {
            return false;
        };
        if self.paragraphs_touched(range) > self.config.confirm_threshold {
            self.mode = Mode::StrikeCmd {
                count: Some(count),
                preview: Some(range),
            };
            return false;
        }
        self.strike(range)
    }

    /// Number of paragraphs in which `range` covers non-whitespace text.
    fn paragraphs_touched(&self, range: Range) -> usize {
        self.paragraph_spans(range)
            .filter(|&(block, start, end)| {
                self.doc.blocks[block]
                    .as_paragraph()
                    .is_some_and(|p| p.touches(start..end))
            })
            .count()
    }

    /// The part of `range` in each block it covers, as `(block, start, end)`.
    fn paragraph_spans(&self, range: Range) -> impl Iterator<Item = (usize, usize, usize)> {
        let last = self.doc.blocks.len() - 1;
        (range.start.block..=range.end.block.min(last)).map(move |block| {
            let start = if block == range.start.block {
                range.start.offset
            } else {
                0
            };
            let end = if block == range.end.block {
                range.end.offset
            } else {
                usize::MAX
            };
            (block, start, end)
        })
    }

    /// Strikes all text in `range`. Verbatim blocks are never struck.
    fn strike(&mut self, range: Range) -> bool {
        if range.start >= range.end {
            return false;
        }
        let spans: Vec<_> = self.paragraph_spans(range).collect();
        let mut changed = false;
        for (block, start, end) in spans {
            if let Block::Paragraph(p) = &mut self.doc.blocks[block]
                && start < end
            {
                changed |= p.strike(start..end);
            }
        }
        changed
    }
}
