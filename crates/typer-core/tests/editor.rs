use typer_core::InputEvent::{self, *};
use typer_core::format;
use typer_core::markdown::import as parse;
use typer_core::{Document, Editor, Mode, Pos, Range, StrikeConfig};

fn editor() -> Editor {
    with_config(StrikeConfig::default())
}

fn with_config(config: StrikeConfig) -> Editor {
    Editor::new(Document::default(), config)
}

/// Types `text`, pressing Enter for each `\n`.
fn type_text(ed: &mut Editor, text: &str) {
    for c in text.chars() {
        ed.handle(if c == '\n' { Enter } else { Text(c.into()) });
    }
}

fn typed(text: &str) -> Editor {
    let mut ed = editor();
    type_text(&mut ed, text);
    ed
}

/// Runs a strike command: Esc, then each key of `keys`.
fn command(ed: &mut Editor, keys: &str) -> bool {
    ed.handle(Esc);
    let mut changed = false;
    for key in keys.chars() {
        changed |= ed.handle(Text(key.into()));
    }
    changed
}

/// The document in the native format, without the header and the final newline.
fn saved(ed: &Editor) -> String {
    let out = format::serialize(ed.document());
    let body = out.strip_prefix(format::HEADER).unwrap();
    let body = body.strip_prefix('\n').unwrap();
    body.strip_suffix('\n').unwrap_or(body).to_owned()
}

fn reloaded(ed: &Editor) -> Document {
    format::parse(&format::serialize(ed.document())).unwrap()
}

fn press(ed: &mut Editor, event: InputEvent, times: usize) {
    for _ in 0..times {
        ed.handle(event.clone());
    }
}

// ---- Typing ----

#[test]
fn typing_appends_and_enter_starts_a_paragraph() {
    let ed = typed("Hello\nworld");
    assert_eq!(saved(&ed), "Hello\nworld");
    assert_eq!(ed.cursor(), Pos::new(1, 5));
}

#[test]
fn empty_paragraphs_are_kept_to_leave_space() {
    let mut ed = typed("a\n");
    assert!(ed.handle(Enter));
    assert!(ed.handle(Enter));
    type_text(&mut ed, "b");
    assert_eq!(saved(&ed), "a\n\n\nb");
    assert_eq!(&reloaded(&ed), ed.document());
    assert!(editor().handle(Enter));
}

#[test]
fn leading_spaces_are_kept_exactly() {
    let ed = typed("    Chapter 1\nText  with  spaces");
    assert_eq!(saved(&ed), "    Chapter 1\nText  with  spaces");
    assert_eq!(&reloaded(&ed), ed.document());
}

#[test]
fn control_characters_are_dropped() {
    let mut ed = typed("a");
    ed.handle(Text("b\tc\u{7}\r".into()));
    assert_eq!(saved(&ed), "abc");
    assert!(!ed.handle(Text("\t".into())));
}

#[test]
fn bold_and_italic_apply_to_text_typed_after_the_toggle() {
    let mut ed = typed("a ");
    ed.handle(ToggleBold);
    type_text(&mut ed, "b ");
    ed.handle(ToggleItalic);
    type_text(&mut ed, "c");
    ed.handle(ToggleBold);
    type_text(&mut ed, " d");
    ed.handle(ToggleItalic);
    type_text(&mut ed, " e");
    assert_eq!(saved(&ed), "a *b _c* d_ e");
    assert!(!ed.bold() && !ed.italic());
}

#[test]
fn toggles_do_not_change_the_document() {
    let mut ed = typed("a");
    assert!(!ed.handle(ToggleBold));
    assert!(ed.bold());
    assert_eq!(saved(&ed), "a");
}

#[test]
fn style_markers_in_text_are_escaped() {
    assert_eq!(
        saved(&typed("# 2*3 is_not [a](b)")),
        "# 2\\*3 is\\_not [a](b)"
    );
}

// ---- Backspace ----

#[test]
fn backspace_strikes_the_previous_unstruck_character() {
    let mut ed = typed("abc");
    assert!(ed.handle(Backspace));
    assert_eq!(saved(&ed), "ab~c~");
    ed.handle(Backspace);
    assert_eq!(saved(&ed), "a~bc~");
}

#[test]
fn held_backspace_skips_whitespace_and_merges_spans() {
    let mut ed = typed("ab cd ");
    press(&mut ed, Backspace, 3);
    assert_eq!(saved(&ed), "a~b cd~ ");
}

#[test]
fn backspace_stops_at_the_start_of_the_paragraph() {
    let mut ed = typed("a\nbc");
    press(&mut ed, Backspace, 5);
    assert_eq!(saved(&ed), "a\n~bc~");
    assert!(!ed.handle(Backspace));

    let mut ed = typed("a\n");
    assert!(
        !ed.handle(Backspace),
        "an empty paragraph has nothing to strike"
    );
    assert_eq!(saved(&ed), "a\n");
}

#[test]
fn backspace_strikes_whole_grapheme_clusters() {
    let mut ed = typed("ae\u{301}👨‍👩‍👧");
    press(&mut ed, Backspace, 2);
    assert_eq!(saved(&ed), "a~e\u{301}👨‍👩‍👧~");
}

#[test]
fn backspace_strikes_whole_verbatim_tokens() {
    let mut ed = Editor::new(parse("See [the docs](x)"), StrikeConfig::default());
    ed.handle(Backspace);
    assert_eq!(saved(&ed), "See ~`[the docs](x)`~");
}

// ---- Strike commands ----

#[test]
fn esc_c_strikes_characters() {
    let mut ed = typed("abcd");
    assert!(command(&mut ed, "c"));
    assert_eq!(saved(&ed), "abc~d~");
    command(&mut ed, "3c");
    assert_eq!(saved(&ed), "a~bcd~");
}

#[test]
fn esc_w_strikes_words() {
    let mut ed = typed("one two three");
    command(&mut ed, "w");
    assert_eq!(saved(&ed), "one two ~three~");

    let mut ed = typed("one two three");
    command(&mut ed, "2w");
    assert_eq!(saved(&ed), "one ~two three~");
}

#[test]
fn a_partly_typed_word_counts_as_one() {
    let mut ed = typed("one tw");
    command(&mut ed, "w");
    assert_eq!(saved(&ed), "one ~tw~");
}

#[test]
fn trailing_whitespace_is_skipped_and_not_struck() {
    let mut ed = typed("one two ");
    command(&mut ed, "w");
    assert_eq!(saved(&ed), "one ~two~ ");
}

#[test]
fn punctuation_belongs_to_the_word() {
    let mut ed = typed("Well, \"hello, world!\"");
    command(&mut ed, "2w");
    assert_eq!(saved(&ed), "Well, ~\"hello, world!\"~");
}

#[test]
fn repeated_commands_count_over_struck_text_by_default() {
    let mut ed = typed("one two three");
    assert!(command(&mut ed, "w"));
    assert!(!command(&mut ed, "w"), "the same word again is a no-op");
    assert_eq!(saved(&ed), "one two ~three~");
    command(&mut ed, "2w");
    assert_eq!(saved(&ed), "one ~two three~");
}

#[test]
fn count_skips_struck_counts_only_unstruck_text() {
    let config = StrikeConfig {
        count_skips_struck: true,
        ..StrikeConfig::default()
    };
    let mut ed = with_config(config);
    type_text(&mut ed, "one two three four");
    command(&mut ed, "w");
    assert!(command(&mut ed, "w"));
    assert_eq!(saved(&ed), "one two ~three four~");
    command(&mut ed, "c");
    assert_eq!(saved(&ed), "one tw~o three four~");
    ed.handle(Backspace);
    command(&mut ed, "s");
    assert_eq!(saved(&ed), "~one two three four~");
}

#[test]
fn motions_stop_at_the_start_of_the_paragraph() {
    let mut ed = typed("a b\nc d");
    command(&mut ed, "5w");
    assert_eq!(saved(&ed), "a b\n~c d~");
    command(&mut ed, "9c");
    command(&mut ed, "9s");
    assert_eq!(saved(&ed), "a b\n~c d~");
}

#[test]
fn motions_in_an_empty_paragraph_strike_nothing() {
    let mut ed = typed("a b\n");
    for keys in ["c", "w", "s"] {
        assert!(!command(&mut ed, keys));
    }
    assert_eq!(saved(&ed), "a b\n");
}

#[test]
fn esc_s_strikes_sentences() {
    let mut ed = typed("First one. Second one? Third");
    command(&mut ed, "s");
    assert_eq!(saved(&ed), "First one. Second one? ~Third~");
    command(&mut ed, "2s");
    assert_eq!(saved(&ed), "First one. ~Second one? Third~");

    let mut ed = typed("Done here! ");
    command(&mut ed, "s");
    assert_eq!(saved(&ed), "~Done here!~ ");
}

#[test]
fn sentences_end_at_punctuation_followed_by_whitespace() {
    let mut ed = typed("He said \"Hi.\" Then e.g.this went on");
    command(&mut ed, "s");
    assert_eq!(saved(&ed), "He said \"Hi.\" ~Then e.g.this went on~");
}

#[test]
fn esc_p_strikes_the_current_paragraph() {
    let mut ed = typed("one\ntwo three");
    command(&mut ed, "p");
    assert_eq!(saved(&ed), "one\n~two three~");
}

#[test]
fn esc_p_in_an_empty_paragraph_strikes_the_previous_one() {
    let mut ed = typed("one\ntwo\n");
    command(&mut ed, "p");
    assert_eq!(saved(&ed), "one\n~two~\n");
}

#[test]
fn esc_p_skips_verbatim_blocks() {
    let mut ed = Editor::new(parse("one\n\n# Heading\n\ntwo"), StrikeConfig::default());
    command(&mut ed, "2p");
    ed.handle(Enter); // two paragraphs: confirm
    assert_eq!(saved(&ed), "~one~\n>|# Heading\n~two~");
}

#[test]
fn paragraph_count_can_be_disabled() {
    let config = StrikeConfig {
        paragraph_count: false,
        ..StrikeConfig::default()
    };
    let mut ed = with_config(config);
    type_text(&mut ed, "one\ntwo");
    command(&mut ed, "3p");
    assert_eq!(saved(&ed), "one\n~two~");
}

// ---- Large-strike confirmation ----

#[test]
fn strikes_over_more_than_one_paragraph_need_confirmation() {
    let mut ed = typed("one\ntwo\nthree");
    assert!(!command(&mut ed, "2p"));
    let preview = Range::new(Pos::new(1, 0), Pos::new(2, 5));
    assert_eq!(
        ed.mode(),
        &Mode::StrikeCmd {
            count: Some(2),
            preview: Some(preview)
        }
    );
    assert_eq!(saved(&ed), "one\ntwo\nthree", "nothing is struck yet");
    assert!(ed.handle(Enter));
    assert_eq!(ed.mode(), &Mode::Typing);
    assert_eq!(saved(&ed), "one\n~two~\n~three~");
}

#[test]
fn a_previewed_strike_is_cancelled_by_esc_or_any_other_key() {
    for key in [Esc, Text("x".into()), Backspace, OtherKey] {
        let mut ed = typed("one\ntwo");
        command(&mut ed, "2p");
        assert!(!ed.handle(key.clone()));
        assert_eq!(ed.mode(), &Mode::Typing);
        assert_eq!(saved(&ed), "one\ntwo", "{key:?} cancels without typing");
    }
}

#[test]
fn the_confirmation_threshold_is_configurable() {
    let config = StrikeConfig {
        confirm_threshold: 2,
        ..StrikeConfig::default()
    };
    let mut ed = with_config(config);
    type_text(&mut ed, "one\ntwo\nthree");
    assert!(command(&mut ed, "2p"));
    assert!(!command(&mut ed, "3p"));
    assert!(matches!(
        ed.mode(),
        Mode::StrikeCmd {
            preview: Some(_),
            ..
        }
    ));
}

#[test]
fn an_empty_current_paragraph_does_not_count_towards_the_threshold() {
    let mut ed = typed("one\n");
    assert!(command(&mut ed, "p"));
    assert_eq!(saved(&ed), "~one~\n");
}

// ---- Pending command state ----

#[test]
fn the_pending_command_is_visible_in_the_mode() {
    let mut ed = typed("a");
    ed.handle(Esc);
    assert_eq!(
        ed.mode(),
        &Mode::StrikeCmd {
            count: None,
            preview: None
        }
    );
    ed.handle(Text("1".into()));
    ed.handle(Text("2".into()));
    assert_eq!(
        ed.mode(),
        &Mode::StrikeCmd {
            count: Some(12),
            preview: None
        }
    );
}

#[test]
fn any_other_key_cancels_a_pending_command_and_is_not_typed() {
    for key in [
        Esc,
        Enter,
        Backspace,
        ToggleBold,
        StrikeWord,
        OtherKey,
        Text("x".into()),
    ] {
        let mut ed = typed("one two");
        ed.handle(Esc);
        ed.handle(Text("2".into()));
        assert!(!ed.handle(key.clone()), "{key:?}");
        assert_eq!(ed.mode(), &Mode::Typing, "{key:?}");
        assert_eq!(saved(&ed), "one two", "{key:?}");
        assert!(!ed.bold());
    }
}

#[test]
fn a_selection_strike_still_applies_while_a_command_is_pending() {
    let mut ed = typed("one two");
    ed.handle(Esc);
    assert!(ed.handle(StrikeRange(Range::new(Pos::new(0, 0), Pos::new(0, 3)))));
    assert_eq!(ed.mode(), &Mode::Typing);
    assert_eq!(saved(&ed), "~one~ two");
}

#[test]
fn a_zero_count_means_one_and_large_counts_are_capped() {
    let mut ed = typed("one two");
    command(&mut ed, "0w");
    assert_eq!(saved(&ed), "one ~two~");
    command(&mut ed, "99999999999w");
    assert_eq!(saved(&ed), "~one two~");
}

#[test]
fn alt_and_cmd_backspace_are_word_and_paragraph_strikes() {
    let mut ed = typed("one\ntwo three");
    assert!(ed.handle(StrikeWord));
    assert_eq!(saved(&ed), "one\ntwo ~three~");
    assert!(ed.handle(StrikeParagraph));
    assert_eq!(saved(&ed), "one\n~two three~");
}

// ---- Selection strikes ----

#[test]
fn selection_strikes_any_written_text() {
    let mut ed = typed("one two three\nfour");
    assert!(ed.handle(StrikeRange(Range::new(Pos::new(0, 4), Pos::new(0, 7)))));
    assert_eq!(saved(&ed), "one ~two~ three\nfour");
}

#[test]
fn selection_strikes_cover_whole_characters_and_skip_edge_whitespace() {
    let mut ed = typed("one two three");
    ed.handle(StrikeRange(Range::new(Pos::new(0, 2), Pos::new(0, 9))));
    assert_eq!(saved(&ed), "on~e two t~hree");
    let mut ed = typed("one two three");
    ed.handle(StrikeRange(Range::new(Pos::new(0, 3), Pos::new(0, 8))));
    assert_eq!(saved(&ed), "one ~two~ three");
}

#[test]
fn selection_strikes_span_paragraphs_without_confirmation() {
    let mut ed = typed("one two\nthree\nfour five");
    assert!(ed.handle(StrikeRange(Range::new(Pos::new(0, 4), Pos::new(2, 4)))));
    assert_eq!(saved(&ed), "one ~two~\n~three~\n~four~ five");
}

#[test]
fn selection_strikes_never_touch_verbatim_blocks() {
    let mut ed = Editor::new(parse("one\n\n- item\n\ntwo"), StrikeConfig::default());
    ed.handle(StrikeRange(Range::new(Pos::new(0, 0), Pos::new(2, 3))));
    assert_eq!(saved(&ed), "~one~\n>|- item\n~two~");
}

#[test]
fn selection_strikes_expand_to_whole_tokens() {
    let mut ed = Editor::new(parse("a [link](url) b"), StrikeConfig::default());
    ed.handle(StrikeRange(Range::new(Pos::new(0, 4), Pos::new(0, 5))));
    assert_eq!(saved(&ed), "a ~`[link](url)`~ b");
}

#[test]
fn empty_and_out_of_range_selections_do_nothing() {
    let mut ed = typed("one");
    assert!(!ed.handle(StrikeRange(Range::new(Pos::new(0, 2), Pos::new(0, 2)))));
    assert!(!ed.handle(StrikeRange(Range::new(Pos::new(0, 2), Pos::new(0, 1)))));
    assert!(!ed.handle(StrikeRange(Range::new(Pos::new(5, 0), Pos::new(6, 1)))));
    assert!(ed.handle(StrikeRange(Range::new(Pos::new(0, 1), Pos::new(9, 9)))));
    assert_eq!(saved(&ed), "o~ne~");
}

// ---- Loading ----

#[test]
fn editing_continues_at_the_end_of_a_loaded_document() {
    let mut ed = Editor::new(parse("Earlier *text*\n"), StrikeConfig::default());
    type_text(&mut ed, " and more");
    assert_eq!(saved(&ed), "Earlier _text_ and more");
}

#[test]
fn a_document_ending_in_a_verbatim_block_gets_a_paragraph_to_type_into() {
    let mut ed = Editor::new(parse("- a list\n"), StrikeConfig::default());
    assert_eq!(ed.document().blocks.len(), 2);
    type_text(&mut ed, "after");
    assert_eq!(saved(&ed), ">|- a list\nafter");
}

#[test]
fn word_count_ignores_struck_words() {
    let mut ed = typed("one two three\nfour");
    command(&mut ed, "w");
    assert_eq!(ed.document().word_count(), 3);
}
