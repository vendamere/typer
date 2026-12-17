use proptest::prelude::{Just, Strategy, prop_assert_eq, prop_oneof, proptest};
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
    let mut ed = typed("ab cd");
    press(&mut ed, Backspace, 3);
    assert_eq!(saved(&ed), "a~b cd~");
}

#[test]
fn backspace_takes_out_trailing_whitespace_before_striking() {
    let mut ed = typed("one  two  ");
    for expected in ["one  two ", "one  two", "one  tw~o~"] {
        assert!(ed.handle(Backspace));
        assert_eq!(saved(&ed), expected);
        assert_eq!(reloaded(&ed), *ed.document());
    }
}

#[test]
fn whitespace_followed_by_anything_is_never_taken_out() {
    let mut ed = typed("a b");
    press(&mut ed, Backspace, 4);
    assert_eq!(saved(&ed), "~a b~", "struck text still holds its place");
}

#[test]
fn whitespace_after_struck_text_is_taken_out() {
    let mut ed = typed("teh");
    ed.handle(StrikeWord);
    type_text(&mut ed, " ");
    assert!(ed.handle(Backspace));
    assert_eq!(saved(&ed), "~teh~");
}

#[test]
fn a_tab_comes_out_a_space_at_a_time() {
    let mut ed = editor();
    ed.handle(Tab);
    press(&mut ed, Backspace, 3);
    assert_eq!(saved(&ed), "     ");
    press(&mut ed, Backspace, 5);
    assert_eq!(saved(&ed), "");
    assert!(!ed.handle(Backspace));
}

#[test]
fn backspace_takes_out_an_accidental_enter() {
    let mut ed = typed("Some words\n");
    assert!(ed.handle(Backspace));
    assert_eq!(saved(&ed), "Some words");
    assert_eq!(ed.cursor(), Pos::new(0, 10));
    type_text(&mut ed, " more");
    assert_eq!(saved(&ed), "Some words more");
    assert_eq!(reloaded(&ed), *ed.document());
}

#[test]
fn whitespace_and_breaks_come_out_as_one_run() {
    let mut ed = typed("word \n\n  ");
    // Two spaces, two breaks and the space before them.
    for _ in 0..5 {
        assert!(ed.backspace_removes_whitespace());
        assert!(ed.handle(Backspace));
    }
    assert_eq!(saved(&ed), "word");
    assert!(!ed.backspace_removes_whitespace(), "the next strikes");
}

#[test]
fn a_break_with_text_after_it_stays_even_struck_text() {
    let mut ed = typed("one\ntwo");
    press(&mut ed, Backspace, 6);
    assert_eq!(saved(&ed), "one\n~two~");
}

#[test]
fn the_paragraph_after_a_verbatim_block_stays() {
    let mut ed = Editor::new(parse("# heading"), StrikeConfig::default());
    let opened = ed.document().clone();
    assert!(!ed.backspace_removes_whitespace());
    assert!(!ed.handle(Backspace));
    assert_eq!(*ed.document(), opened);

    // A break typed after it comes out as usual.
    ed.handle(Enter);
    assert!(ed.handle(Backspace));
    assert_eq!(*ed.document(), opened);
}

#[test]
fn taking_out_a_break_makes_the_paragraph_before_current() {
    let mut ed = typed("one two\nthree four\n");
    assert_eq!(ed.word_count(), 4);
    ed.handle(Backspace);
    assert_eq!(ed.word_count(), 4);
    ed.handle(StrikeWord);
    assert_eq!(saved(&ed), "one two\nthree ~four~");
    assert_eq!(ed.word_count(), 3);
}

#[test]
fn a_removed_break_ends_the_chance_to_accent() {
    let mut ed = typed("cafe");
    ed.handle(Enter);
    ed.handle(Backspace);
    assert!(!replace(&mut ed, "é"));
    assert_eq!(saved(&ed), "cafe");
}

#[test]
fn only_backspace_takes_out_a_break() {
    let range = Range::new(Pos::new(0, 0), Pos::new(1, 0));
    for event in [StrikeWord, StrikeRange(range), OtherKey, Esc] {
        let mut ed = typed("word\n");
        ed.handle(event.clone());
        assert_eq!(ed.document().blocks.len(), 2, "{event:?}");
    }
}

#[test]
fn backspace_takes_out_any_unicode_whitespace() {
    for space in ["\u{a0}", "\u{3000}", "\u{2003}"] {
        let mut ed = typed(&format!("a{space}"));
        ed.handle(Backspace);
        assert_eq!(saved(&ed), "a", "{space:?}");
    }
}

#[test]
fn backspace_never_takes_out_verbatim_content() {
    use typer_core::{Block, Paragraph, Run, Style};
    // A hard break is whitespace, but it is verbatim.
    let paragraph = Paragraph::from_runs([
        Run::text("ab", Style::PLAIN),
        Run::verbatim("\\\n", Style::PLAIN),
    ]);
    let doc = Document {
        blocks: vec![Block::Paragraph(paragraph)],
    };
    let mut ed = Editor::new(doc, StrikeConfig::default());
    ed.handle(Backspace);
    let paragraph = ed.document().paragraph(0).unwrap();
    assert_eq!(paragraph.text(), "ab\\\n");
    assert!(paragraph.runs().iter().any(|run| run.style.struck));
}

#[test]
fn other_strikes_never_take_out_whitespace() {
    for keys in ["c", "w", "s", "p"] {
        let mut ed = typed("word  ");
        command(&mut ed, keys);
        assert!(saved(&ed).ends_with("  "), "{keys}");
    }
    let mut ed = typed("word  ");
    ed.handle(StrikeWord);
    assert_eq!(saved(&ed), "~word~  ");
    ed.handle(StrikeRange(Range::new(Pos::new(0, 4), Pos::new(0, 6))));
    assert_eq!(saved(&ed), "~word~  ");
}

#[test]
fn backspace_stops_at_the_start_of_the_paragraph() {
    let mut ed = typed("a\nbc");
    press(&mut ed, Backspace, 5);
    assert_eq!(saved(&ed), "a\n~bc~");
    assert!(!ed.handle(Backspace));

    let mut ed = editor();
    assert!(
        !ed.handle(Backspace),
        "an empty document has nothing to strike"
    );
}

#[test]
fn backspace_strikes_whole_grapheme_clusters() {
    let mut ed = typed("ae\u{301}👨‍👩‍👧");
    press(&mut ed, Backspace, 2);
    assert_eq!(saved(&ed), "a~e\u{301}👨‍👩‍👧~");
}

/// A mark typed after a space joins it in one cluster. Only the mark can be struck, and once it
/// is, Backspace moves on rather than striking it again for ever.
#[test]
fn backspace_moves_past_a_space_carrying_a_mark() {
    let mut ed = typed("ab \u{301}");
    assert!(ed.handle(Backspace), "strikes the mark");
    assert!(ed.handle(Backspace), "strikes b");
    assert!(ed.handle(Backspace), "strikes a");
    assert!(!ed.handle(Backspace), "nothing left");
    assert!(ed.document().paragraph(0).unwrap().is_fully_struck());
    assert_eq!(reloaded(&ed), ed.document().clone());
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
fn the_word_shortcut_is_a_word_strike() {
    let mut ed = typed("one\ntwo three");
    assert!(ed.handle(StrikeWord));
    assert_eq!(saved(&ed), "one\ntwo ~three~");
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

#[test]
fn tab_types_eight_spaces() {
    let mut ed = editor();
    assert!(ed.handle(Tab));
    type_text(&mut ed, "indented");
    assert!(ed.handle(Tab));
    assert_eq!(saved(&ed), "        indented        ");
    assert_eq!(reloaded(&ed), *ed.document());
}

#[test]
fn tab_cancels_a_pending_command_and_is_not_typed() {
    let mut ed = typed("word");
    ed.handle(Esc);
    assert!(!ed.handle(Tab));
    assert_eq!(*ed.mode(), Mode::Typing);
    assert_eq!(saved(&ed), "word");
}

#[test]
fn tabs_survive_markdown() {
    let mut ed = editor();
    for event in [
        Tab,
        Text("title".into()),
        Enter,
        Tab,
        Enter,
        Text("a".into()),
        Tab,
        Text("b".into()),
    ] {
        ed.handle(event);
    }
    let markdown = typer_core::markdown::export(ed.document());
    assert_eq!(&parse(&markdown), ed.document());
}

fn replace(ed: &mut Editor, text: &str) -> bool {
    ed.handle(ReplaceTyped(text.into()))
}

#[test]
fn the_letter_just_typed_can_become_an_accented_form_of_itself() {
    for (typed_letter, accented) in [
        ("e", "é"),
        ("E", "Ê"),
        ("a", "æ"),
        ("o", "ø"),
        ("s", "ß"),
        ("n", "ñ"),
        ("l", "ł"),
    ] {
        let mut ed = typed(&format!("caf{typed_letter}"));
        assert_eq!(ed.just_typed(), typed_letter.chars().next());
        assert!(replace(&mut ed, accented), "{typed_letter} to {accented}");
        assert_eq!(saved(&ed), format!("caf{accented}"));
        assert_eq!(reloaded(&ed), *ed.document());
    }
}

#[test]
fn an_accent_keeps_the_letters_style() {
    let mut ed = editor();
    ed.handle(ToggleBold);
    type_text(&mut ed, "cafe");
    assert!(replace(&mut ed, "é"));
    assert_eq!(saved(&ed), "*café*");
}

#[test]
fn nothing_but_an_accented_form_of_that_letter_can_replace_it() {
    for other in ["a", "á", "É", "x", " ", "", "ée", "🚆", "日"] {
        let mut ed = typed("cafe");
        assert!(!ed.can_replace_typed(other), "{other:?}");
        assert!(!replace(&mut ed, other), "{other:?}");
        assert_eq!(saved(&ed), "cafe");
    }
    for unaccentable in ["x", "q", "1", ".", " ", "é"] {
        assert_eq!(typed(unaccentable).just_typed(), None, "{unaccentable:?}");
    }
}

#[test]
fn only_one_replacement_is_allowed() {
    let mut ed = typed("cafe");
    assert!(replace(&mut ed, "é"));
    assert!(!replace(&mut ed, "è"));
    assert_eq!(saved(&ed), "café");

    // Closing the menu sends the letter itself, which uses the replacement up.
    let mut ed = typed("cafe");
    assert!(!replace(&mut ed, "e"));
    assert!(!replace(&mut ed, "é"));
    assert_eq!(saved(&ed), "cafe");
}

#[test]
fn any_other_input_ends_the_chance_to_replace() {
    let range = Range::new(Pos::new(0, 0), Pos::new(0, 2));
    for event in [
        Text(" ".into()),
        Enter,
        Tab,
        Backspace,
        Esc,
        ToggleBold,
        ToggleItalic,
        StrikeRange(range),
        StrikeWord,
        OtherKey,
    ] {
        let mut ed = typed("cafe");
        ed.handle(event.clone());
        let before = saved(&ed);
        assert!(!replace(&mut ed, "é"), "{event:?}");
        assert_eq!(saved(&ed), before, "{event:?}");
    }
}

#[test]
fn text_inserted_at_once_and_opened_documents_cannot_be_replaced() {
    let mut ed = editor();
    ed.handle(Text("cafe".into()));
    assert!(!replace(&mut ed, "é"), "several chars at once");

    let mut ed = Editor::new(parse("cafe"), StrikeConfig::default());
    assert!(!replace(&mut ed, "é"), "opened");
}

#[test]
fn a_motion_key_is_never_replaceable() {
    let mut ed = typed("one two");
    command(&mut ed, "c");
    assert!(!replace(&mut ed, "ç"));
    assert_eq!(saved(&ed), "one tw~o~");
}

fn any_event() -> impl Strategy<Value = InputEvent> {
    let pos = || (0usize..8, 0usize..24).prop_map(|(block, offset)| Pos::new(block, offset));
    prop_oneof![
        6 => "[a-ce .!\u{301}\u{65e5}]{1,6}".prop_map(Text),
        2 => "[0-9cwsp]".prop_map(Text),
        4 => Just(Enter),
        1 => Just(Tab),
        2 => proptest::sample::select(vec!["à", "ç", "é", "a", "c"]).prop_map(|t| ReplaceTyped(t.into())),
        6 => Just(Backspace),
        3 => Just(Esc),
        1 => Just(StrikeWord),
        1 => Just(ToggleBold),
        1 => Just(OtherKey),
        3 => (pos(), pos()).prop_map(|(a, b)| StrikeRange(Range::new(a.min(b), a.max(b)))),
    ]
}

proptest! {
    #[test]
    fn the_running_word_count_matches_a_full_count(
        start in proptest::sample::select(vec![
            "",
            "one two\n\n~~three~~ four",
            "para\n\n# not counted\n\n[a link](x) here",
            "words\n\n# ends with a block",
        ]),
        skips_struck in proptest::bool::ANY,
        events in proptest::collection::vec(any_event(), 0..80),
    ) {
        let config = StrikeConfig { count_skips_struck: skips_struck, ..StrikeConfig::default() };
        let mut ed = Editor::new(parse(start), config);
        prop_assert_eq!(ed.word_count(), ed.document().word_count());
        for event in events {
            ed.handle(event);
            prop_assert_eq!(ed.word_count(), ed.document().word_count());
        }
    }
}

proptest! {
    /// The exceptions can't grow: whatever happens, what was written only ever changes by the
    /// last char becoming an accented form right after it was typed, or by Backspace taking out
    /// whitespace at the very end: one char, or the break of an empty paragraph.
    #[test]
    fn written_text_only_changes_by_the_two_exceptions(
        start in proptest::sample::select(vec!["", "one two", "para\n\n# verbatim", "# verbatim"]),
        events in proptest::collection::vec(any_event(), 0..80),
    ) {
        // Each block's text, and whether it is a paragraph.
        let blocks = |ed: &Editor| -> Vec<(bool, String)> {
            ed.document().blocks.iter().map(|block| match block {
                typer_core::Block::Paragraph(p) => (true, p.text()),
                typer_core::Block::Verbatim(text) => (false, text.clone()),
            }).collect()
        };
        let mut ed = Editor::new(parse(start), StrikeConfig::default());
        let mut fresh_letter = false;
        for event in events {
            let typing = *ed.mode() == Mode::Typing;
            let before = blocks(&ed);
            ed.handle(event.clone());
            let after = blocks(&ed);
            let last = before.len() - 1;
            let appended = after.len() >= before.len()
                && after[..last] == before[..last]
                && after[last].0 == before[last].0
                && after[last].1.starts_with(before[last].1.as_str());
            if after.len() < before.len() {
                // A break: one empty paragraph after another paragraph, and nothing else.
                proptest::prop_assert!(typing && event == Backspace, "{:?}", event);
                proptest::prop_assert!(before[last].1.is_empty() && before[last - 1].0);
                prop_assert_eq!(&after[..], &before[..last]);
            } else if !appended {
                prop_assert_eq!(after.len(), before.len());
                prop_assert_eq!(&after[..last], &before[..last]);
                let mut kept = before[last].1.chars();
                let removed = kept.next_back().unwrap();
                match &event {
                    Backspace => {
                        proptest::prop_assert!(typing && removed.is_whitespace());
                        prop_assert_eq!(after[last].1.as_str(), kept.as_str());
                    }
                    ReplaceTyped(_) => {
                        proptest::prop_assert!(fresh_letter);
                        let mut now = after[last].1.chars();
                        let new = now.next_back().unwrap();
                        prop_assert_eq!(now.as_str(), kept.as_str());
                        // Checked against a table of its own, not the editor's.
                        let base = match new {
                            'à' => 'a',
                            'ç' => 'c',
                            'é' => 'e',
                            _ => new,
                        };
                        proptest::prop_assert!(
                            base == removed && new != removed,
                            "{removed:?} became {new:?}"
                        );
                    }
                    _ => proptest::prop_assert!(false, "{:?} changed written text", event),
                }
            }
            proptest::prop_assert!(after.last().unwrap().0, "the document ends with a paragraph");
            if start.is_empty() && after != before {
                prop_assert_eq!(reloaded(&ed), ed.document().clone());
            }
            fresh_letter = matches!(&event, Text(t) if t.chars().count() == 1) && after != before;
        }
    }
}
