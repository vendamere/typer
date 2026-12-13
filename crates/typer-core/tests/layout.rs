use typer_core::markdown::import as parse;
use typer_core::{Cursor, Document, Editor, InputEvent, Line, StrikeConfig, layout};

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
fn the_cursor_follows_trailing_spaces_up_to_the_margin() {
    let mut ed = Editor::new(Document::default(), StrikeConfig::default());
    ed.handle(InputEvent::Text("abc  ".into()));
    assert_eq!(
        layout(ed.document(), 72, 30).cursor,
        Cursor { line: 0, column: 5 }
    );
    assert_eq!(
        layout(ed.document(), 4, 30).cursor,
        Cursor { line: 0, column: 4 }
    );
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
