use proptest::prelude::{Just, Strategy, prop_assert_eq, prop_oneof, proptest};
use typer_core::markdown::import as parse;
use typer_core::{Cursor, Document, Editor, InputEvent, Line, Pos, Range, StrikeConfig, layout};

fn text(block: usize, start: usize, end: usize) -> Line {
    Line::Text { block, start, end }
}

#[test]
fn blocks_are_separated_by_blank_lines() {
    let doc = parse("one two three\n\n# Head\n\nfour");
    let layout = layout(&doc, 8, 30);
    assert_eq!(
        layout.lines,
        [
            text(0, 0, 8),
            text(0, 8, 13),
            Line::Blank,
            text(1, 0, 6),
            Line::Blank,
            text(2, 0, 4),
        ]
    );
    assert_eq!(layout.cursor, Cursor { line: 5, column: 4 });
}

#[test]
fn line_breaks_inside_blocks_are_kept() {
    let doc = parse("hard\\\nbreak\n\n- a\n- b");
    assert_eq!(
        layout(&doc, 72, 30).lines,
        [
            text(0, 0, 5),
            text(0, 6, 11),
            Line::Blank,
            text(1, 0, 3),
            text(1, 4, 7)
        ]
    );
}

#[test]
fn an_empty_paragraph_is_one_empty_line_holding_the_cursor() {
    let mut ed = Editor::new(parse("one"), StrikeConfig::default());
    ed.handle(InputEvent::Enter);
    let layout = layout(ed.document(), 72, 30);
    assert_eq!(layout.lines, [text(0, 0, 3), Line::Blank, text(1, 0, 0)]);
    assert_eq!(layout.cursor, Cursor { line: 2, column: 0 });
}

#[test]
fn the_cursor_follows_trailing_spaces_past_the_margin() {
    let mut ed = Editor::new(Document::default(), StrikeConfig::default());
    ed.handle(InputEvent::Text("abc  ".into()));
    assert_eq!(
        layout(ed.document(), 72, 30).cursor,
        Cursor { line: 0, column: 5 }
    );
    // The second space hangs, so the cursor is at the start of the next line.
    assert_eq!(
        layout(ed.document(), 4, 30).cursor,
        Cursor { line: 1, column: 0 }
    );
}

#[test]
fn only_the_end_of_the_document_gets_a_line_for_the_cursor() {
    let mut ed = Editor::new(Document::default(), StrikeConfig::default());
    ed.handle(InputEvent::Text("abcd ".into()));
    assert_eq!(
        layout(ed.document(), 4, 30).lines,
        [text(0, 0, 5), text(0, 5, 5)]
    );
    ed.handle(InputEvent::Enter);
    ed.handle(InputEvent::Text("x".into()));
    assert_eq!(
        layout(ed.document(), 4, 30).lines,
        [text(0, 0, 5), Line::Blank, text(1, 0, 1)]
    );
}

/// Backspace can take out whitespace without striking, so each removal has to show: otherwise
/// the next press, made because nothing seemed to happen, strikes for good.
#[test]
fn every_whitespace_char_at_the_end_moves_the_cursor() {
    for columns in 1..12 {
        for word in ["", "x", "xxx", "xxxxxxxxxxxxxxxxxxxx", "日本"] {
            let mut ed = Editor::new(Document::default(), StrikeConfig::default());
            ed.handle(InputEvent::Text(word.into()));
            let mut cursors = vec![layout(ed.document(), columns, 30).cursor];
            for space in [" ", "\u{a0}", " ", "\u{3000}", " ", " ", " ", " ", " ", " "].repeat(3) {
                ed.handle(InputEvent::Text(space.into()));
                cursors.push(layout(ed.document(), columns, 30).cursor);
            }
            for pair in cursors.windows(2) {
                assert_ne!(pair[0], pair[1], "{word:?} in {columns} columns");
            }
        }
    }
}

#[test]
fn lines_are_grouped_into_pages() {
    let doc = parse("a\n\nb\n\nc");
    let layout = layout(&doc, 72, 2);
    assert_eq!(layout.page_count(), 3);
    assert_eq!(layout.page(0), [text(0, 0, 1), Line::Blank]);
    assert_eq!(layout.page(2), [text(2, 0, 1)]);
    assert_eq!(layout.page(3), []);
    assert_eq!(layout.cursor_page(), 2);
}

#[test]
fn an_empty_document_has_one_page() {
    let layout = layout(&Document::default(), 72, 30);
    assert_eq!(layout.page_count(), 1);
    assert_eq!(layout.cursor, Cursor { line: 0, column: 0 });
}

/// Updates are checked to be incremental by damaging a line they have no reason to touch: a full
/// layout would repair it.
#[test]
fn an_update_rewraps_only_the_last_block() {
    let mut ed = Editor::new(parse("first\n\nlast"), StrikeConfig::default());
    let mut lines = layout(ed.document(), 72, 30);
    lines.lines[0] = Line::Blank;
    for event in [InputEvent::Text("!".into()), InputEvent::Enter] {
        ed.handle(event);
        lines.update(ed.document());
        assert_eq!(lines.lines[0], Line::Blank);
    }
    assert_eq!(lines.lines.last(), Some(&text(2, 0, 0)));
}

#[test]
fn a_strike_rewraps_nothing() {
    let mut ed = Editor::new(parse("one two three"), StrikeConfig::default());
    let mut lines = layout(ed.document(), 8, 30);
    assert_eq!(lines.lines.len(), 2);
    lines.lines[0] = Line::Blank;
    assert!(ed.handle(InputEvent::Backspace));
    lines.update(ed.document());
    assert_eq!(lines.lines[0], Line::Blank);
}

#[test]
fn an_update_sees_whitespace_replaced_by_text_of_the_same_length() {
    let mut ed = Editor::new(parse("aaa bbb"), StrikeConfig::default());
    ed.handle(InputEvent::Text(" ".into()));
    let mut updated = layout(ed.document(), 7, 30);
    ed.handle(InputEvent::Backspace);
    ed.handle(InputEvent::Text("b".into()));
    updated.update(ed.document());
    assert_eq!(updated, layout(ed.document(), 7, 30));
    assert_eq!(updated.lines.len(), 2);
}

#[test]
fn taking_out_a_break_rewraps_only_the_paragraph_before() {
    let mut ed = Editor::new(parse("first\n\none two three"), StrikeConfig::default());
    ed.handle(InputEvent::Enter);
    let mut updated = layout(ed.document(), 8, 30);
    updated.lines[0] = Line::Blank;
    ed.handle(InputEvent::Backspace);
    updated.update(ed.document());
    assert_eq!(
        updated.lines,
        [Line::Blank, Line::Blank, text(1, 0, 8), text(1, 8, 13)]
    );
    assert_eq!(updated.cursor, Cursor { line: 3, column: 5 });
}

fn any_event() -> impl Strategy<Value = InputEvent> {
    let pos = || (0usize..8, 0usize..30).prop_map(|(block, offset)| Pos::new(block, offset));
    prop_oneof![
        // Includes clusters that join up with what was typed before: combining marks, ZWJ
        // emoji, flags and a variation selector that makes a narrow char wide.
        6 => "[a-c .\u{301}\u{200d}\u{fe0f}\u{2764}\u{1f469}\u{1f1e6}\u{65e5}\u{a0}]{1,8}"
            .prop_map(InputEvent::Text),
        2 => "[0-9cwsp]".prop_map(InputEvent::Text),
        2 => Just(InputEvent::Text("\t".into())),
        3 => Just(InputEvent::Enter),
        1 => Just(InputEvent::Tab),
        3 => proptest::sample::select(vec!["a", "c", "e"]).prop_map(|t| InputEvent::Text(t.into())),
        3 => proptest::sample::select(vec!["æ", "ç", "é"])
            .prop_map(|t| InputEvent::ReplaceTyped(t.into())),
        6 => Just(InputEvent::Backspace),
        2 => Just(InputEvent::Esc),
        1 => Just(InputEvent::StrikeWord),
        1 => Just(InputEvent::ToggleItalic),
        2 => (pos(), pos())
            .prop_map(|(a, b)| InputEvent::StrikeRange(Range::new(a.min(b), a.max(b)))),
    ]
}

proptest! {
    #[test]
    fn updating_gives_the_same_layout_as_starting_again(
        start in proptest::sample::select(vec![
            "",
            "one two three four",
            "para\n\n# verbatim\n\n[a link](x) here",
            "ends with a block\n\n- a\n- b",
            "hard\\\nbreak in the last paragraph",
            "\u{a0}\n\n\u{a0}",
        ]),
        columns in 1usize..20,
        events in proptest::collection::vec(any_event(), 0..80),
    ) {
        let mut ed = Editor::new(parse(start), StrikeConfig::default());
        let mut updated = layout(ed.document(), columns, 7);
        for event in events {
            ed.handle(event);
            updated.update(ed.document());
            prop_assert_eq!(&updated, &layout(ed.document(), columns, 7));
        }
    }

    #[test]
    fn an_empty_layout_can_be_updated(
        columns in 1usize..20,
        events in proptest::collection::vec(any_event(), 0..10),
    ) {
        // A document with no blocks at all, before the editor adds the paragraph it types into.
        let mut updated = layout(&Document::default(), columns, 7);
        let mut ed = Editor::new(Document::default(), StrikeConfig::default());
        for event in events {
            ed.handle(event);
            updated.update(ed.document());
            prop_assert_eq!(&updated, &layout(ed.document(), columns, 7));
        }
    }
}
