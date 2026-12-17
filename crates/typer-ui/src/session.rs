//! An open document as the UI sees it: the editor, its layout and what is in view.

use typer_core::{Document, Editor, InputEvent, Layout, Mode, Range, StrikeConfig, layout};

use crate::keys::Flip;

// These become `typer.toml` options in M5.
pub const COLUMNS: usize = 72;
pub const LINES_PER_PAGE: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    /// Following the cursor, with the carriage line at a fixed height.
    Live,
    /// A fixed page (0-based), reached with the arrow keys.
    Page(usize),
}

#[derive(Debug)]
pub struct Session {
    editor: Editor,
    layout: Layout,
    view: View,
    swallow_repeat: bool,
    /// The letter just typed is being held, so the accent menu is probably open.
    accent_menu: bool,
    /// Counts changes to the document, so autosave can tell whether there is anything to save
    /// without comparing documents.
    revision: u64,
}

impl Session {
    pub fn new(doc: Document, columns: usize, lines_per_page: usize) -> Session {
        let editor = Editor::new(doc, StrikeConfig::default());
        Session {
            layout: layout(editor.document(), columns, lines_per_page),
            editor,
            view: View::Live,
            swallow_repeat: false,
            accent_menu: false,
            revision: 0,
        }
    }

    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Goes up by one with every change to the document.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Replaces the whole document (a newer version was loaded), with a new editor and a full
    /// layout. The page being looked at stays if it still exists, so a viewer paging through
    /// isn't sent to the end by every save made elsewhere. Anything pending (a strike command,
    /// bold or italic) is dropped.
    pub fn replace_document(&mut self, doc: Document) {
        let (columns, lines_per_page) = (self.layout.columns, self.layout.lines_per_page);
        let view = self.view;
        let revision = self.revision + 1;
        *self = Session::new(doc, columns, lines_per_page);
        self.revision = revision;
        if let View::Page(page) = view
            && page < self.layout.page_count()
        {
            self.view = view;
        }
    }

    /// The range of a large strike waiting to be confirmed.
    pub fn preview(&self) -> Option<Range> {
        match self.editor.mode() {
            Mode::StrikeCmd { preview, .. } => *preview,
            Mode::Typing => None,
        }
    }

    /// Applies an event. Returns whether it was writing (typing, Enter, Tab or Backspace),
    /// during which the document info fades.
    pub fn apply(&mut self, event: InputEvent) -> bool {
        self.accent_menu = false;
        let was_typing = *self.editor.mode() == Mode::Typing;
        let writing = was_typing
            && matches!(
                event,
                InputEvent::Text(_)
                    | InputEvent::ReplaceTyped(_)
                    | InputEvent::Enter
                    | InputEvent::Tab
                    | InputEvent::Backspace
            );
        // These act at the cursor, so show it. The others leave the page being looked at alone.
        if !matches!(
            event,
            InputEvent::StrikeRange(_)
                | InputEvent::ToggleBold
                | InputEvent::ToggleItalic
                | InputEvent::OtherKey
        ) {
            self.view = View::Live;
        }

        let removing = was_typing
            && event == InputEvent::Backspace
            && self.editor.backspace_removes_whitespace();
        let changed = self.editor.handle(event);
        if changed {
            self.revision += 1;
            self.layout.update(self.editor.document());
        }

        // A key that finishes something mustn't carry on as ordinary input when it is held:
        // the `p` of `Esc 3p` would cancel its own preview, and Backspace clearing out spaces
        // would run on into striking the word before them, for good. (Breaks are part of the
        // same run.) Selection strikes are the same: see `strike_selection`.
        let resolved = !was_typing && *self.editor.mode() == Mode::Typing;
        let cleared = removing && !self.editor.backspace_removes_whitespace();
        if resolved || cleared || self.preview().is_some() {
            self.swallow_repeat = true;
        }
        changed && writing
    }

    /// A strike key was pressed with text selected. `range` is `None` if the selection holds
    /// no document text. Either way the key is used up: held, it would go on striking at the
    /// cursor.
    pub fn strike_selection(&mut self, range: Option<Range>) {
        self.apply(range.map_or(InputEvent::OtherKey, InputEvent::StrikeRange));
        self.swallow_repeat = true;
    }

    pub fn swallows_repeat(&self) -> bool {
        self.swallow_repeat
    }

    /// A key auto-repeated. macOS opens the accent menu when that is the letter just typed
    /// (where letters repeat instead, the next one typed closes this again).
    pub fn key_repeated(&mut self, key: &str) {
        if let Some(letter) = self.editor.just_typed()
            && key.chars().eq([letter])
        {
            self.accent_menu = true;
        }
    }

    /// Esc or Enter closing the accent menu with nothing chosen. Safari hides these keys as part
    /// of input-method handling, but Chrome passes them on, and they mustn't start a strike
    /// command or a paragraph. Returns whether the key was used up this way.
    pub fn close_accent_menu(&mut self, key: &str) -> bool {
        if !(self.accent_menu && matches!(key, "Escape" | "Enter")) {
            return false;
        }
        self.apply(InputEvent::OtherKey);
        true
    }

    /// A new key press (not an auto-repeat) ends swallowing.
    pub fn fresh_press(&mut self) {
        self.swallow_repeat = false;
    }

    /// Whether the accent menu is probably open, so keys may belong to it.
    pub fn accent_menu_open(&self) -> bool {
        self.accent_menu
    }

    /// Input that isn't text typed or the accent menu's (a new key press, a dead key, the
    /// mouse): it ends the chance to accent the letter just typed, without cancelling a pending
    /// command.
    pub fn other_input(&mut self) {
        if *self.editor.mode() == Mode::Typing && self.editor.just_typed().is_some() {
            self.editor.handle(InputEvent::OtherKey);
        }
    }

    /// The mouse was used or the window lost focus, either of which closes the accent menu
    /// without a choice.
    pub fn accent_menu_closed(&mut self) {
        self.accent_menu = false;
        self.other_input();
    }

    /// Flips pages. While a command is pending the arrow cancels it instead, except during a
    /// preview, which can be paged through before confirming.
    pub fn flip(&mut self, direction: Flip) {
        match self.editor.mode() {
            // Paging is input too.
            Mode::Typing => {
                self.editor.handle(InputEvent::OtherKey);
                self.accent_menu = false;
            }
            Mode::StrikeCmd { preview: None, .. } => {
                self.apply(InputEvent::OtherKey);
                return;
            }
            // It mustn't reach the editor during a preview, which it would cancel.
            Mode::StrikeCmd { .. } => {}
        }
        // The last fixed page is the one holding the line just above the live view. With none
        // above it, everything is already in view.
        let live_top = self.live_top();
        if live_top <= 0 {
            self.view = View::Live;
            return;
        }
        let last = self.layout.page_of_line(live_top as usize - 1);
        self.view = match (self.view, direction) {
            (View::Live, Flip::Back) => View::Page(last),
            (View::Live, Flip::Forward) => View::Live,
            (View::Page(page), Flip::Back) => View::Page(page.saturating_sub(1)),
            (View::Page(page), Flip::Forward) if page < last => View::Page(page + 1),
            (View::Page(_), Flip::Forward) => View::Live,
        };
    }

    pub fn is_live(&self) -> bool {
        self.view == View::Live
    }

    /// The screen row of the carriage line, about two-thirds of the way down.
    fn carriage_row(&self) -> usize {
        self.layout.lines_per_page * 2 / 3
    }

    fn live_top(&self) -> isize {
        self.layout.cursor.line as isize - self.carriage_row() as isize
    }

    /// The document line on the top screen row. It is negative while the paper hasn't scrolled
    /// as far as the carriage line.
    pub fn top(&self) -> isize {
        match self.view {
            View::Live => self.live_top(),
            View::Page(page) => (page * self.layout.lines_per_page) as isize,
        }
    }

    /// Where the next text will appear in the live view, even while paging. The hidden input
    /// goes here, so that the system's accent menu and input-method windows open next to it.
    pub fn caret(&self) -> (usize, usize) {
        (self.carriage_row(), self.layout.cursor.column)
    }

    /// The cursor's screen row and column, if it is in view.
    pub fn cursor(&self) -> Option<(usize, usize)> {
        let cursor = self.layout.cursor;
        let row = usize::try_from(cursor.line as isize - self.top()).ok()?;
        (row < self.layout.lines_per_page).then_some((row, cursor.column))
    }

    /// The page shown (1-based).
    pub fn page_number(&self) -> usize {
        1 + match self.view {
            View::Live => self.layout.cursor_page(),
            View::Page(page) => page,
        }
    }

    pub fn words(&self) -> usize {
        self.editor.word_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use typer_core::{Pos, format};

    /// A session with a 12-line screen, so the carriage is on row 8.
    fn session(paragraphs: usize) -> Session {
        let mut source = format!("{}\n", format::HEADER);
        for n in 0..paragraphs {
            source += &format!("paragraph {n}\n");
        }
        Session::new(format::parse(&source).unwrap(), 40, 12)
    }

    fn text(session: &mut Session, text: &str) -> bool {
        session.apply(InputEvent::Text(text.into()))
    }

    fn command(session: &mut Session, keys: &str) {
        session.apply(InputEvent::Esc);
        for key in keys.chars() {
            text(session, &key.to_string());
        }
    }

    fn saved(session: &Session) -> String {
        format::serialize(session.editor().document())
    }

    #[test]
    fn the_carriage_stays_at_the_same_row() {
        let mut s = session(0);
        assert_eq!(s.cursor(), Some((8, 0)));
        for _ in 0..20 {
            s.apply(InputEvent::Enter);
            assert_eq!(s.cursor(), Some((8, 0)));
        }
    }

    #[test]
    fn a_document_that_fits_in_the_live_view_has_nothing_to_flip_to() {
        // Five blocks are nine lines: exactly up to the carriage.
        let mut s = session(5);
        s.flip(Flip::Back);
        assert!(s.is_live());
    }

    #[test]
    fn flipping_back_and_forward_shows_every_line() {
        for paragraphs in 1..40 {
            let mut s = session(paragraphs);
            let count = s.layout().lines.len();
            let mut seen = vec![false; count];
            let mut look = |s: &Session| {
                for row in 0..12 {
                    if let Ok(line) = usize::try_from(s.top() + row)
                        && line < count
                    {
                        seen[line] = true;
                    }
                }
            };
            look(&s);
            for _ in 0..count {
                s.flip(Flip::Back);
                look(&s);
            }
            assert!(seen.iter().all(|&l| l), "{paragraphs} paragraphs");

            let mut flips = 0;
            while !s.is_live() {
                s.flip(Flip::Forward);
                flips += 1;
                assert!(flips <= count, "never returned to the live view");
            }
        }
    }

    #[test]
    fn back_stops_at_the_first_page_and_forward_at_the_live_view() {
        let mut s = session(30);
        for _ in 0..20 {
            s.flip(Flip::Back);
        }
        assert_eq!((s.top(), s.page_number()), (0, 1));
        for _ in 0..20 {
            s.flip(Flip::Forward);
        }
        assert!(s.is_live());
    }

    #[test]
    fn typing_snaps_back_to_the_live_view() {
        let mut s = session(30);
        s.flip(Flip::Back);
        assert!(!s.is_live());
        text(&mut s, "!");
        assert!(s.is_live());
    }

    #[test]
    fn a_selection_strike_stays_on_the_page() {
        let mut s = session(30);
        s.flip(Flip::Back);
        let top = s.top();
        s.strike_selection(Some(Range::new(Pos::new(20, 0), Pos::new(20, 9))));
        assert!(saved(&s).contains("~paragraph~ 20"));
        assert_eq!(s.top(), top);
    }

    #[test]
    fn a_preview_can_be_paged_through_and_confirmed() {
        let mut s = session(30);
        command(&mut s, "20p");
        let preview = s.preview();
        assert!(preview.is_some());
        s.flip(Flip::Back);
        s.flip(Flip::Back);
        assert_eq!(s.preview(), preview);
        assert!(!s.is_live());
        s.apply(InputEvent::Enter);
        assert_eq!(s.preview(), None);
        assert!(s.is_live());
        assert!(saved(&s).contains("paragraph 9\n~paragraph 10~"));
    }

    #[test]
    fn an_arrow_cancels_a_pending_command_without_flipping() {
        let mut s = session(30);
        command(&mut s, "3");
        s.flip(Flip::Back);
        assert_eq!(*s.editor().mode(), Mode::Typing);
        assert!(s.is_live());
    }

    #[test]
    fn a_held_key_is_swallowed_once_it_has_finished_something() {
        let mut s = session(3);
        s.strike_selection(Some(Range::new(Pos::new(0, 0), Pos::new(0, 4))));
        assert!(s.swallows_repeat(), "selection strike");

        s.fresh_press();
        s.strike_selection(None);
        assert!(s.swallows_repeat(), "selection with no text");

        s.fresh_press();
        command(&mut s, "2");
        assert!(!s.swallows_repeat(), "a count is not finished");
        text(&mut s, "p");
        assert!(s.swallows_repeat(), "preview");

        s.fresh_press();
        s.apply(InputEvent::Esc);
        assert!(s.swallows_repeat(), "cancelled");

        s.fresh_press();
        text(&mut s, "x");
        assert!(!s.swallows_repeat(), "typing repeats");
    }

    #[test]
    fn the_caret_is_the_cursor_and_stays_put_while_paging() {
        let mut s = session(30);
        assert_eq!(Some(s.caret()), s.cursor());
        let caret = s.caret();
        s.flip(Flip::Back);
        assert_eq!(s.caret(), caret);
    }

    #[test]
    fn paging_ends_the_chance_to_accent() {
        let mut s = session(30);
        text(&mut s, "e");
        s.flip(Flip::Back);
        assert_eq!(s.editor().just_typed(), None);
    }

    #[test]
    fn esc_and_enter_close_an_open_accent_menu_and_do_nothing_else() {
        for key in ["Escape", "Enter"] {
            let mut s = session(1);
            text(&mut s, "e");
            assert!(!s.close_accent_menu(key), "not held");
            s.key_repeated("e");
            let before = saved(&s);
            assert!(s.close_accent_menu(key));
            assert_eq!(saved(&s), before);
            assert_eq!(*s.editor().mode(), Mode::Typing);
            assert!(!s.close_accent_menu(key), "only once");
        }
    }

    #[test]
    fn a_menu_closed_by_the_mouse_leaves_esc_and_enter_alone() {
        for key in ["Escape", "Enter"] {
            let mut s = session(1);
            text(&mut s, "e");
            s.key_repeated("e");
            s.accent_menu_closed();
            assert!(!s.close_accent_menu(key), "{key}");
            assert_eq!(s.editor().just_typed(), None, "{key}");
        }
    }

    #[test]
    fn other_input_ends_the_chance_to_accent_but_not_a_command() {
        let mut s = session(1);
        text(&mut s, "e");
        s.other_input();
        assert_eq!(s.editor().just_typed(), None);
        command(&mut s, "2");
        s.other_input();
        assert_eq!(
            *s.editor().mode(),
            Mode::StrikeCmd {
                count: Some(2),
                preview: None
            }
        );
    }

    #[test]
    fn a_letter_that_repeats_does_not_leave_a_menu_open() {
        let mut s = session(1);
        text(&mut s, "e");
        s.key_repeated("e");
        text(&mut s, "e");
        assert!(!s.close_accent_menu("Escape"));
    }

    #[test]
    fn a_held_backspace_clearing_whitespace_stops_before_the_word() {
        let mut s = session(1);
        text(&mut s, "  ");
        s.apply(InputEvent::Backspace);
        assert!(!s.swallows_repeat(), "a space is left");
        s.apply(InputEvent::Backspace);
        assert!(s.swallows_repeat(), "the next would strike");

        s.fresh_press();
        s.apply(InputEvent::Backspace);
        assert!(saved(&s).contains("~0~"), "a new press strikes");
        assert!(!s.swallows_repeat(), "and repeats as before");
    }

    #[test]
    fn a_held_backspace_goes_through_breaks_and_stops_before_the_word() {
        let mut s = session(1);
        text(&mut s, " ");
        s.apply(InputEvent::Enter);
        s.apply(InputEvent::Enter);
        for _ in 0..2 {
            s.apply(InputEvent::Backspace);
            assert!(!s.swallows_repeat(), "more to take out");
        }
        s.apply(InputEvent::Backspace);
        assert!(s.swallows_repeat(), "the next would strike");
        assert_eq!(saved(&s), format!("{}\nparagraph 0\n", format::HEADER));
        assert_eq!(
            s.cursor().map(|(row, _)| row),
            Some(8),
            "on the carriage line"
        );
    }

    #[test]
    fn taking_out_a_break_from_a_fixed_page_snaps_back() {
        let mut s = session(30);
        s.apply(InputEvent::Enter);
        s.flip(Flip::Back);
        s.apply(InputEvent::Backspace);
        assert!(s.is_live());
        assert_eq!(s.layout(), &layout(s.editor().document(), 40, 12));
    }

    #[test]
    fn a_selection_with_no_text_strikes_nothing() {
        let mut s = session(2);
        let before = saved(&s);
        s.strike_selection(None);
        assert_eq!(saved(&s), before);
    }

    #[test]
    fn the_word_count_follows_every_edit() {
        let mut s = session(1);
        assert_eq!(s.words(), 2);
        assert!(text(&mut s, " more"), "writing fades the document info");
        assert_eq!(s.words(), 3);
        command(&mut s, "w");
        assert_eq!(s.words(), 2);
    }

    #[test]
    fn the_revision_counts_changes_to_the_document() {
        let mut s = session(0);
        assert_eq!(s.revision(), 0);
        text(&mut s, "a");
        assert_eq!(s.revision(), 1);
        s.apply(InputEvent::ToggleBold);
        s.apply(InputEvent::Esc);
        s.apply(InputEvent::OtherKey);
        s.flip(Flip::Back);
        assert_eq!(
            s.revision(),
            1,
            "nothing that leaves the document alone counts"
        );
        command(&mut s, "w");
        assert_eq!(s.revision(), 2, "a strike counts");
    }

    #[test]
    fn replacing_the_document_keeps_the_page_in_view() {
        let mut s = session(40);
        s.flip(Flip::Back);
        s.flip(Flip::Back);
        let page = s.page_number();
        let before = s.revision();
        let mut longer = s.editor().document().clone();
        longer
            .blocks
            .push(typer_core::Block::Paragraph(typer_core::Paragraph::new()));
        s.replace_document(longer);
        assert_eq!(s.page_number(), page);
        assert!(!s.is_live());
        assert_eq!(s.revision(), before + 1);

        s.replace_document(session(1).editor().document().clone());
        assert!(s.is_live(), "the page no longer exists");
    }
}
