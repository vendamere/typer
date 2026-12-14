mod common;

use common::*;
use proptest::prelude::*;
use typer_core::markdown::{export, import};
use typer_core::{
    Block, Document, Editor, InputEvent, Paragraph, Pos, Range, Run, RunKind, StrikeConfig, Style,
};

fn doc(blocks: impl IntoIterator<Item = Block>) -> Document {
    Document {
        blocks: blocks.into_iter().collect(),
    }
}

fn text(s: &str) -> Block {
    paragraph([Run::text(s, PLAIN)])
}

/// Serializes a single paragraph of plain text.
fn escaped(s: &str) -> String {
    export(&doc([text(s)]))
}

#[test]
fn parses_paragraphs_and_styles() {
    assert_eq!(
        import("Plain **bold** *it* ~~gone~~ __b__ _i_\n\nSecond\n"),
        doc([
            paragraph([
                Run::text("Plain ", PLAIN),
                Run::text("bold", BOLD),
                Run::text(" ", PLAIN),
                Run::text("it", ITALIC),
                Run::text(" ", PLAIN),
                Run::text("gone", STRUCK),
                Run::text(" ", PLAIN),
                Run::text("b", BOLD),
                Run::text(" ", PLAIN),
                Run::text("i", ITALIC),
            ]),
            text("Second"),
        ])
    );
}

#[test]
fn parses_nested_and_adjacent_emphasis() {
    let both = Style {
        bold: true,
        italic: true,
        struck: false,
    };
    assert_eq!(import("***a***"), doc([paragraph([Run::text("a", both)])]));
    assert_eq!(
        import("*a **b** c*"),
        doc([paragraph([
            Run::text("a ", ITALIC),
            Run::text("b", both),
            Run::text(" c", ITALIC),
        ])])
    );
    assert_eq!(
        import("**a***b*"),
        doc([paragraph([Run::text("a", BOLD), Run::text("b", ITALIC)])])
    );
    assert_eq!(
        import("un*believ*able"),
        doc([paragraph([
            Run::text("un", PLAIN),
            Run::text("believ", ITALIC),
            Run::text("able", PLAIN),
        ])])
    );
}

#[test]
fn reads_escapes() {
    assert_eq!(
        import("\\*not italic\\* \\\\ \\# x"),
        doc([text("*not italic* \\ # x")])
    );
}

#[test]
fn unsupported_inline_markdown_becomes_verbatim_tokens() {
    let src = "See [the docs](https://e.x/a_(b)) and ![img](i.png), `a*b*c`, <b>tag</b>, \
               <https://e.x>, &amp;, [^1] and [ref][r].";
    let parsed = import(src);
    let tokens: Vec<&str> = parsed.blocks[0]
        .as_paragraph()
        .unwrap()
        .runs()
        .iter()
        .filter(|r| r.kind == typer_core::RunKind::Verbatim)
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(
        tokens,
        [
            "[the docs](https://e.x/a_(b))",
            "![img](i.png)",
            "`a*b*c`",
            "<b>",
            "</b>",
            "<https://e.x>",
            "&amp;",
            "[^1]",
            "[ref][r]",
        ]
    );
    assert_eq!(export(&parsed), format!("{src}\n"));
}

#[test]
fn stray_delimiters_are_kept_as_written() {
    for src in [
        "2 * 3 = 6",
        "snake_case_name",
        "**unclosed",
        "a ~ b ~~~ c",
        "a ` b",
        "a [ b ] c",
        "line one\\\nline two",
        "a \\b c",
        "< not a tag, <unclosed",
    ] {
        assert_eq!(export(&import(src)), format!("{src}\n"), "{src:?}");
        assert!(
            matches!(import(src).blocks[..], [Block::Paragraph(_)]),
            "{src:?}"
        );
    }
}

#[test]
fn unsupported_blocks_become_verbatim() {
    let src = "\
# Title

Intro with *style*.

- one
- two

  continued item

```rust
fn main() {

    println!(\"hi\");
}
```

> quote

| a | b |
|---|---|
| 1 | 2 |

<!-- a comment

over two paragraphs -->

    indented code

[ref]: https://example.com

Text
===

***

Closing paragraph.
";
    let parsed = import(src);
    let verbatim = |s: &str| Block::Verbatim(s.into());
    assert_eq!(
        parsed.blocks,
        [
            verbatim("# Title"),
            paragraph([
                Run::text("Intro with ", PLAIN),
                Run::text("style", ITALIC),
                Run::text(".", PLAIN),
            ]),
            // Adjacent verbatim chunks are merged into one block.
            verbatim(
                &[
                    "- one\n- two",
                    "  continued item",
                    "```rust\nfn main() {\n\n    println!(\"hi\");\n}\n```",
                    "> quote",
                    "| a | b |\n|---|---|\n| 1 | 2 |",
                    "<!-- a comment\n\nover two paragraphs -->",
                    "    indented code",
                    "[ref]: https://example.com",
                    "Text\n===",
                    "***",
                ]
                .join("\n\n"),
            ),
            text("Closing paragraph."),
        ]
    );
    assert_eq!(
        export(&parsed),
        src,
        "a canonical file round-trips byte-for-byte"
    );
}

#[test]
fn soft_line_breaks_become_spaces() {
    let src = "A paragraph  \n   wrapped\nby another editor.\n";
    assert_eq!(
        import(src),
        doc([text("A paragraph wrapped by another editor.")])
    );
}

#[test]
fn normalizes_layout_and_equivalent_syntax() {
    assert_eq!(export(&import("\r\n\r\na\r\n\r\n\r\n\r\nb")), "a\n\nb\n");
    assert_eq!(export(&import("__b__ _i_")), "**b** *i*\n");
    assert_eq!(export(&import("~~a~~ ~~b~~ *c* *d*")), "~~a b~~ *c d*\n");
    assert_eq!(export(&import("")), "");
    assert_eq!(export(&import("\n  \n")), "");
}

#[test]
fn serializer_escapes_markdown_syntax_in_text() {
    assert_eq!(
        escaped("2*3 a_b ~x~ `c` [d] \\"),
        "2\\*3 a\\_b \\~x\\~ \\`c\\` \\[d\\] \\\\\n"
    );
    assert_eq!(escaped("a <b c < d"), "a \\<b c < d\n");
    assert_eq!(escaped("AT&T &amp; &#42;"), "AT&T \\&amp; \\&#42;\n");
    assert_eq!(escaped("Wow! ![x]"), "Wow! !\\[x\\]\n");
}

#[test]
fn serializer_escapes_block_syntax_at_paragraph_start() {
    for (typed, written) in [
        ("# not a heading", "\\# not a heading"),
        ("> not a quote", "\\> not a quote"),
        ("- not a list", "\\- not a list"),
        ("+ not a list", "\\+ not a list"),
        ("1. not a list", "1\\. not a list"),
        ("12) not a list", "12\\) not a list"),
        ("---", "\\---"),
        ("===", "\\==="),
        ("|-|", "\\|-|"),
        ("<div>", "\\<div>"),
        ("-5 degrees", "-5 degrees"),
        ("#hashtag", "#hashtag"),
    ] {
        assert_eq!(escaped(typed), format!("{written}\n"));
        assert_eq!(import(&escaped(typed)), doc([text(typed)]), "{typed:?}");
    }
}

#[test]
fn styled_spans_round_trip() {
    let all = Style {
        bold: true,
        italic: true,
        struck: true,
    };
    let d = doc([paragraph([
        Run::text("a", BOLD),
        Run::text("b", ITALIC),
        Run::text("c", all),
        Run::text("d", STRUCK),
        Run::text(" e ", PLAIN),
        Run::verbatim("[x](y)", STRUCK),
        Run::text(" ", PLAIN),
        Run::verbatim("[ref]", PLAIN),
        Run::text("(z)", PLAIN),
    ])]);
    assert!(
        export(&d).ends_with(" [ref]\\(z)\n"),
        "a ( after a reference link is escaped"
    );
    assert_eq!(import(&export(&d)), d);
}

/// Every non-whitespace char, with whether it is struck: what export must never change. A hard
/// break is whitespace, though its source starts with a backslash.
fn text_and_strikes(doc: &Document) -> Vec<(char, bool)> {
    doc.blocks
        .iter()
        .filter_map(Block::as_paragraph)
        .flat_map(Paragraph::runs)
        .filter(|run| run.kind == RunKind::Text || run.text != "\\\n")
        .flat_map(|run| {
            let struck = run.style.struck;
            run.text
                .chars()
                .filter(|c| !c.is_whitespace())
                .map(move |c| (c, struck))
        })
        .collect()
}

#[test]
fn stray_markers_that_would_collide_are_imported_as_text() {
    // `>` and the last `a` are italic; no single choice of italic marker can be written next
    // to a bare `*` here, so the `*` becomes text, which is exported escaped.
    let imported = import("*>*a*_a_");
    assert_eq!(
        imported,
        doc([paragraph([
            Run::text(">", ITALIC),
            Run::text("a*", PLAIN),
            Run::text("a", ITALIC),
        ])])
    );
    assert_eq!(import(&export(&imported)), imported);
}

#[test]
fn markdown_that_used_to_change_on_export_is_stable() {
    for src in [
        // A stray marker next to an emphasis marker.
        "*>*a*_a_",
        "_*_*_*",
        "**_*_*",
        "*_\\\n*_",
        "~~\\\n~a~~",
        "__a_*_*",
        "*_*a*_a_",
        "_* *_a*_",
        "*`a`_`_*",
        "*`_\\\n*_",
        // Soft line breaks joining into what reads as a block.
        "_\n__",
        "**\n**",
        "[\n[]:",
        "[]\n]:",
        // Line endings, and a file that is only an empty paragraph.
        "\r",
        "a\r",
        "\u{a0}",
        // Indents mixing no-break spaces, spaces and tabs.
        "\u{a0}\n\u{a0}\t",
        "\u{a0} \u{a0}x",
        "\u{a0}\tx",
    ] {
        let imported = import(src);
        let markdown = export(&imported);
        assert_eq!(import(&markdown), imported, "{src:?} as {markdown:?}");
    }
}

#[test]
fn a_lone_carriage_return_is_a_line_ending() {
    assert_eq!(import("one\r\rtwo\r"), import("one\n\ntwo\n"));
}

#[test]
fn a_colon_typed_after_a_reference_keeps_it_a_reference() {
    let mut ed = Editor::new(import("[^1]"), StrikeConfig::default());
    ed.handle(InputEvent::Text(": see above".into()));
    let markdown = export(ed.document());
    assert_eq!(markdown, "[^1]\\: see above\n");
    assert_eq!(&import(&markdown), ed.document());
    assert_eq!(
        ed.document().paragraph(0).unwrap().runs()[0].kind,
        RunKind::Verbatim
    );
}

#[test]
fn an_unclosed_block_is_closed_once_something_follows_it() {
    for (src, closer) in [
        ("```\ncode", "```"),
        ("````rust\ncode\n```", "````"),
        ("~~~\ncode", "~~~"),
        ("- item\n  ```\n  code", "  ```"),
        ("<!-- comment", "-->"),
        ("<PRE>\ntext", "</pre>"),
        ("<script>\ncode", "</script>"),
        ("<style>\ncss", "</style>"),
        ("<textarea>\ntext", "</textarea>"),
        ("<?php", "?>"),
        ("<!DOCTYPE html", ">"),
        ("<![CDATA[\ndata", "]]>"),
        ("Intro\n\n```\ncode\n\nmore code", "```"),
    ] {
        let mut ed = Editor::new(import(src), StrikeConfig::default());
        assert_eq!(
            export(ed.document()),
            format!("{src}\n"),
            "untouched: {src:?}"
        );

        ed.handle(InputEvent::Text("typed words".into()));
        ed.handle(InputEvent::StrikeWord);
        let markdown = export(ed.document());
        assert_eq!(markdown, format!("{src}\n{closer}\n\ntyped ~~words~~\n"));

        let back = import(&markdown);
        assert_eq!(back.blocks.last(), ed.document().blocks.last(), "{src:?}");
        assert_eq!(export(&back), markdown, "{src:?}");
    }
}

#[test]
fn blank_paragraphs_typed_after_an_unclosed_block_are_outside_it() {
    let mut ed = Editor::new(import("```\ncode"), StrikeConfig::default());
    ed.handle(InputEvent::Enter);
    assert_eq!(
        export(ed.document()),
        "```\ncode\n```\n\n\u{a0}\n\n\u{a0}\n"
    );
}

#[test]
fn closed_blocks_never_get_a_closer() {
    for src in [
        "```\ncode\n```",
        "~~~\ncode\n~~~~",
        "<!-- c -->",
        "<pre>x</PRE>",
        "- a list",
        "    ``` indented code",
    ] {
        let mut ed = Editor::new(import(src), StrikeConfig::default());
        ed.handle(InputEvent::Text("after".into()));
        assert_eq!(
            export(ed.document()),
            format!("{src}\n\nafter\n"),
            "{src:?}"
        );
    }
}

// ---- Property tests ----

const ALPHABET: &[char] = &[
    'a', 'b', 'Z', '1', '9', ' ', ' ', ' ', '.', '!', '?', '*', '_', '~', '`', '[', ']', '(', ')',
    '<', '>', '&', '#', ';', '-', '+', '=', '|', ':', '\\', '/', '"', 'é', '日', '😀', '\u{a0}',
];

const TOKENS: &[&str] = &[
    "[a](b)",
    "![i](x.png)",
    "`c`",
    "``a`b``",
    "<b>",
    "</i>",
    "&amp;",
    "&#42;",
    "<https://e.x>",
    "[^1]",
    "[ref]",
    "[t][r]",
];

const VERBATIM_BLOCKS: &[&str] = &[
    "# Heading",
    "## Sub *x*",
    "- one\n- two",
    "1. first\n2. second",
    "> quote\n> more",
    "```rust\nfn main() {}\n\n// x\n```",
    "~~~\ncode\n~~~",
    "| a | b |\n|---|---|\n| 1 | 2 |",
    "<!-- note\n\nstill note -->",
    "    indented code",
    "[ref]: https://example.com",
    "***",
    "Title\n=====",
];

fn typed_text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(ALPHABET), 1..10)
        .prop_map(|cs| cs.into_iter().collect())
}

/// Typed text, sometimes after a verbatim token. Tokens are never adjacent: in real documents
/// they only come from parsing, and adjacent tokens are then the exact bytes they were parsed
/// from (`parsing_any_markdown_is_stable` covers that).
fn runs() -> impl Strategy<Value = Vec<Run>> {
    let token = prop::option::weighted(0.3, (prop::sample::select(TOKENS), style()));
    (token, typed_text(), style()).prop_map(|(token, t, s)| {
        let token = token.map(|(text, style)| Run::verbatim(text, style));
        token.into_iter().chain([Run::text(t, s)]).collect()
    })
}

/// A paragraph as typer would produce it. Leading whitespace is typed spaces. (A paragraph of
/// exactly one space is excluded: it exports like an empty paragraph, and imports as one.)
fn typed_paragraph() -> impl Strategy<Value = Paragraph> {
    let indent = prop::collection::vec(Just(' '), 0..5).prop_map(String::from_iter);
    (
        indent,
        (typed_text(), style()),
        prop::collection::vec(runs(), 0..6),
    )
        .prop_map(|(indent, (t, s), rest)| {
            let first = [Run::text(indent, Style::PLAIN), Run::text(t, s)];
            Paragraph::from_runs(first.into_iter().chain(rest.into_iter().flatten()))
        })
        .prop_filter("leading whitespace is typed spaces", |p| {
            let text = p.text();
            let lead = &text[..text.len() - text.trim_start().len()];
            lead.chars().all(|c| c == ' ') && text != " "
        })
}

fn document() -> impl Strategy<Value = Document> {
    let block = prop_oneof![
        3 => typed_paragraph().prop_map(Block::Paragraph),
        1 => Just(Block::Paragraph(Paragraph::new())),
        1 => prop::sample::select(VERBATIM_BLOCKS).prop_map(|s| Block::Verbatim(s.into())),
    ];
    prop::collection::vec(block, 0..6)
        .prop_map(|blocks| Document {
            // Import merges adjacent verbatim chunks into one block.
            blocks: merge_verbatim(blocks, "\n\n"),
        })
        // A lone empty paragraph is a new document, written as an empty file.
        .prop_filter("not a new document", |doc| {
            doc != &Document {
                blocks: vec![Block::Paragraph(Paragraph::new())],
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// Documents round-trip exactly, except that bold and italic crossing inside a word may be
    /// made uniform per word. Text and strikes are always exact.
    #[test]
    fn documents_round_trip(doc in document()) {
        let markdown = export(&doc);
        let back = import(&markdown);
        prop_assert_eq!(back.blocks.len(), doc.blocks.len(), "markdown: {:?}", markdown);
        for (back, block) in back.blocks.iter().zip(&doc.blocks) {
            match (back, block) {
                (Block::Paragraph(back), Block::Paragraph(p)) if back != p => {
                    prop_assert_eq!(back, &p.with_uniform_word_styles(), "markdown: {:?}", markdown);
                }
                _ => prop_assert_eq!(back, block, "markdown: {:?}", markdown),
            }
        }
    }

    #[test]
    fn exact_when_bold_and_italic_never_cross_inside_a_word(p in typed_paragraph()) {
        let p = p.with_uniform_word_styles();
        let doc = Document { blocks: vec![Block::Paragraph(p)] };
        prop_assert_eq!(import(&export(&doc)), doc);
    }

    #[test]
    fn stray_markers_and_odd_line_endings_are_stable(
        src in "[a *_~`\\\\\\[\\]:>\n\r\u{a0}]{0,24}",
    ) {
        let doc = import(&src);
        let markdown = export(&doc);
        prop_assert_eq!(import(&markdown), doc, "markdown: {:?}", markdown);
    }

    /// Editing can put any styles next to any imported token.
    #[test]
    fn an_edited_import_keeps_its_text_and_strikes(
        src in "[a *_~`\\\\\\[\\]():!&;.]{1,24}",
        strikes in prop::collection::vec((0usize..24, 1usize..6), 0..4),
        typed in "[a *_~`:(!.]{0,4}",
        bold in any::<bool>(),
    ) {
        let imported = import(&src);
        let mut ed = Editor::new(imported, StrikeConfig::default());
        for (start, len) in strikes {
            let range = Range::new(Pos::new(0, start), Pos::new(0, start + len));
            ed.handle(InputEvent::StrikeRange(range));
        }
        if bold {
            ed.handle(InputEvent::ToggleBold);
        }
        ed.handle(InputEvent::Text(typed));
        let markdown = export(ed.document());
        let back = import(&markdown);
        prop_assert_eq!(
            text_and_strikes(&back),
            text_and_strikes(ed.document()),
            "markdown: {:?}",
            markdown
        );
    }

    #[test]
    fn what_is_typed_after_any_block_stays_outside_it(
        lines in prop::collection::vec(
            prop::sample::select(vec![
                "```", "````", "~~~", "  ```", "```rust", "<!--", "-->", "<pre>", "</pre>",
                "<?", "?>", "<!X", ">", "- item", "  more", "    code", "text", "",
            ]),
            1..7,
        ),
        typed in "[a *_~`<>!?:#-]{1,8}",
        strike in any::<bool>(),
    ) {
        let imported = import(&lines.join("\n"));
        prop_assume!(matches!(imported.blocks.last(), Some(Block::Verbatim(_))));
        let mut ed = Editor::new(imported, StrikeConfig::default());
        ed.handle(InputEvent::Text(typed));
        if strike {
            ed.handle(InputEvent::StrikeWord);
        }
        let markdown = export(ed.document());
        let back = import(&markdown);
        // A paragraph of only whitespace may come back as an empty one, but none is swallowed.
        prop_assert_eq!(back.blocks.len(), ed.document().blocks.len(), "{:?}", markdown);
        prop_assert_eq!(
            text_and_strikes(&back),
            text_and_strikes(ed.document()),
            "{:?}",
            markdown
        );
        prop_assert_eq!(export(&import(&markdown)), export(&back));
    }

    /// The same for tokens no import makes, which a hand-edited `.typer` file can hold.
    #[test]
    fn any_tokens_keep_their_text_and_strikes(
        parts in prop::collection::vec(
            (any::<bool>(), "[a *_~`\\\\\\[\\]()<>:!&;#\n-]{1,5}", style()),
            1..6,
        ),
    ) {
        let p = Paragraph::from_runs(parts.into_iter().map(|(token, text, style)| {
            // Text never holds a line break; tokens can.
            if token {
                Run::verbatim(text, style)
            } else {
                Run::text(text.replace('\n', " "), style)
            }
        }));
        let doc = doc([Block::Paragraph(p)]);
        let markdown = export(&doc);
        prop_assert_eq!(
            text_and_strikes(&import(&markdown)),
            text_and_strikes(&doc),
            "markdown: {:?}",
            markdown
        );
    }

    #[test]
    fn parsing_any_markdown_is_stable(src in "[a-z *_~`\\\\\\[\\]()<>&#;!.\n-]{0,40}") {
        let doc = import(&src);
        let markdown = export(&doc);
        prop_assert_eq!(import(&markdown), doc, "markdown: {:?}", markdown);
    }
}

#[test]
fn empty_paragraphs_and_leading_spaces_export_as_no_break_spaces() {
    let d = doc([
        text("   Chapter 1"),
        Block::Paragraph(Paragraph::new()),
        Block::Paragraph(Paragraph::new()),
        text("Text"),
        Block::Paragraph(Paragraph::new()),
    ]);
    let written = "\u{a0}\u{a0}\u{a0}Chapter 1\n\n\u{a0}\n\n\u{a0}\n\nText\n\n\u{a0}\n";
    assert_eq!(export(&d), written);
    assert_eq!(import(written), d);
    assert_eq!(export(&doc([Block::Paragraph(Paragraph::new())])), "");
}
