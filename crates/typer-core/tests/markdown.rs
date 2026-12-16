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

/// An editor that has just opened this Markdown.
fn editing(src: &str) -> Editor {
    Editor::new(import(src), StrikeConfig::default())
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

/// What export must never change in a block.
#[derive(Debug, PartialEq)]
enum Kept {
    /// A paragraph's words, each char with whether it is struck. Whitespace may change, so only
    /// where it separates words counts. (A hard break is whitespace, though its source starts
    /// with a backslash.)
    Paragraph(Vec<Vec<(char, bool)>>),
    Verbatim(String),
}

fn has_words(doc: &Document) -> bool {
    text_and_strikes(doc)
        .iter()
        .any(|kept| !matches!(kept, Kept::Paragraph(words) if words.is_empty()))
}

fn text_and_strikes(doc: &Document) -> Vec<Kept> {
    doc.blocks
        .iter()
        .map(|block| match block {
            Block::Verbatim(text) => Kept::Verbatim(text.clone()),
            Block::Paragraph(p) => {
                let mut words = vec![Vec::new()];
                for run in p.runs() {
                    let hard_break = run.kind == RunKind::Verbatim && run.text == "\\\n";
                    for c in run.text.chars() {
                        if hard_break || c.is_whitespace() {
                            words.push(Vec::new());
                        } else {
                            words.last_mut().unwrap().push((c, run.style.struck));
                        }
                    }
                }
                words.retain(|w| !w.is_empty());
                Kept::Paragraph(words)
            }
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
    let mut ed = editing("[^1]");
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
        ("<!-- comment", "-->"),
        ("<PRE>\ntext", "</pre>"),
        ("<script>\ncode", "</script>"),
        ("<style>\ncss", "</style>"),
        ("<?php", "?>"),
        ("<!DOCTYPE html", ">"),
        ("<textarea>\ntext", "</textarea>"),
        ("<![CDATA[\ndata", "]]>"),
        ("Intro\n\n```\ncode\n\nmore code", "```"),
        // Indented less than any list item's content.
        (" ~~~\ncode", "~~~"),
        // Found to swallow what follows on `main`. The list item's fence ends with the item.
        ("<pre>x", "</pre>"),
        ("- ```\n  code\n\n```", "```"),
        // Ended by any type-1 end tag, so the fence after it is what is open.
        ("<pre>\n</style>\n\n```\ncode", "```"),
        ("<script>\nx</pre>\n\n~~~", "~~~"),
        ("<pre>\n</textarea>\n\n```", "```"),
    ] {
        let mut ed = editing(src);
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
    let mut ed = editing("```\ncode");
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
        // The end marker may overlap the opener.
        "<!-->",
        "<!--->",
        "<?>",
        // Inside a list item or HTML block, or after its fence's real closer. (Rendering checked
        // with cmark-gfm: what follows is outside these, and nothing is added to them.)
        "1. ```sh\n   cmd\n   ```",
        "- ```\n  code\n  ```",
        "- item\n  ```\n  code\n- next",
        "- item\n  ```\n  code",
        "- item\n  <!-- note",
        "<div>\n```",
        // Indented 2 after a blank line: still in the list item, which ends it.
        "- a\n\n  ```\n  code",
        // Any of these end tags ends any of these blocks.
        "<pre>\n</style>",
        "<script>\nx</pre>",
        "<pre>\n</textarea>",
        // cmark-gfm (CommonMark 0.29) doesn't read `<!` and a lowercase letter as an HTML block.
        "<!doctype html",
        "<!x\n\n~~~",
    ] {
        let mut ed = editing(src);
        ed.handle(InputEvent::Text("after".into()));
        assert_eq!(
            export(ed.document()),
            format!("{src}\n\nafter\n"),
            "{src:?}"
        );
    }
}

#[test]
fn a_raw_html_block_ends_at_any_type_1_end_tag() {
    let imported = import("<pre>\n</textarea>\n</pre>\n\npara *x*\n\nmore");
    assert_eq!(
        imported,
        doc([
            Block::Verbatim("<pre>\n</textarea>\n</pre>".into()),
            paragraph([Run::text("para ", PLAIN), Run::text("x", ITALIC)]),
            text("more"),
        ])
    );
}

#[test]
fn an_untouched_import_of_a_block_left_open_is_exported_as_it_was() {
    // Open, but not certainly (it could be inside a list item or HTML block): nothing is closed,
    // and the empty paragraph to type into isn't written for the block to swallow.
    for src in [
        "Intro\n<!-- note",
        "- item\n  ```\n  code",
        "<!x\n\n~~~",
        "  ```\ncode",
    ] {
        let mut markdown = format!("{src}\n");
        for _ in 0..3 {
            let ed = editing(&markdown);
            markdown = export(ed.document());
            assert_eq!(markdown, format!("{src}\n"), "{src:?}");
        }
    }
}

#[test]
fn closed_blocks_before_a_paragraph_never_get_a_closer() {
    for src in [
        "1. ```sh\n   cmd\n   ```\n\nNext paragraph.",
        "- item\n  ```\n  code\n\nText.",
        "<div>\n```\n\nText.",
    ] {
        let mut ed = editing(src);
        ed.handle(InputEvent::Text("after".into()));
        assert_eq!(
            export(ed.document()),
            format!("{src}\n\nafter\n"),
            "{src:?}"
        );
    }
}

#[test]
fn a_link_definition_needs_a_label_and_a_colon_right_after_it() {
    // Joined, the lines start with `[` and hold `]:`, but not as a definition's label.
    let src = "[Docs](https://e.x) explain\nthe `[label]: url` syntax.";
    assert_eq!(
        import(src),
        doc([paragraph([
            Run::verbatim("[Docs](https://e.x)", PLAIN),
            Run::text(" explain the ", PLAIN),
            Run::verbatim("`[label]: url`", PLAIN),
            Run::text(" syntax.", PLAIN),
        ])])
    );
    assert_eq!(
        export(&import(src)),
        "[Docs](https://e.x) explain the `[label]: url` syntax.\n"
    );
    // Real definitions are verbatim blocks.
    for src in ["[label]: url", "[^1]: note", "[a\\]b]: url"] {
        assert_eq!(import(src), doc([Block::Verbatim(src.into())]), "{src:?}");
    }
    // And these aren't definitions.
    for src in ["[a [b]]: url", "[]: url", "[ ]: url", "[a] : url"] {
        assert!(
            matches!(import(src).blocks[..], [Block::Paragraph(_)]),
            "{src:?}"
        );
    }
}

#[test]
fn only_the_stray_that_collides_becomes_text() {
    // Typed after a stray backslash, `=` would turn it into an escape. Only that backslash is
    // written escaped: the URL's underscores and the single tildes are left as they were.
    for (src, written) in [
        (
            "See https://e.x/a_b_c and C:\\",
            "See https://e.x/a_b_c and C:\\\\=\n",
        ),
        ("~old~ and C:\\", "~old~ and C:\\\\=\n"),
    ] {
        let mut ed = editing(src);
        ed.handle(InputEvent::Text("=".into()));
        let markdown = export(ed.document());
        assert_eq!(markdown, written, "{src:?}");
        assert_eq!(
            text_and_strikes(&import(&markdown)),
            text_and_strikes(ed.document())
        );
    }
}

#[test]
fn a_hard_break_gives_way_before_a_construct_or_emphasis() {
    // A bold link, then a hard break with nothing after it, which would end the paragraph.
    let doc = typer_core::format::parse("typer 1\n*see `[x](u)`*`\\\\\\n`\n").unwrap();
    assert_eq!(export(&doc), "**see [x](u)** \n");
}

#[test]
fn import_and_export_take_linear_time() {
    for (what, src) in [
        ("ampersands", "R&D ".repeat(40_000)),
        ("colons after brackets", "x [a]: y ".repeat(40_000)),
        ("escaped images", "\\![a](b) ".repeat(40_000)),
        ("escaped link tails", "[a]\\(b) ".repeat(40_000)),
        ("escaped entities", "\\&amp; ".repeat(40_000)),
        ("emphasis", "***a**b*c_d__e ".repeat(20_000)),
        ("closers without openers", "a* ".repeat(80_000)),
        ("single tildes", "~a~~ ".repeat(40_000)),
        ("unmatched backticks", "`a ".repeat(40_000)),
        (
            "a paragraph needing fallbacks",
            format!("{} *>*a*_a_", "[".repeat(40_000)),
        ),
    ] {
        let start = std::time::Instant::now();
        let doc = import(&src);
        export(&doc);
        assert_within(start, what);
    }
}

/// Imports `src`, types after it, and checks the export: verbatim blocks are kept, apart from a
/// line closing the last one, and what is typed is kept outside them whenever such a line is
/// added (or always, if `must_stay_outside`).
fn typed_after(
    src: &str,
    typed: String,
    strike: bool,
    must_stay_outside: bool,
) -> Result<(), TestCaseError> {
    let imported = import(src);
    prop_assume!(matches!(imported.blocks.last(), Some(Block::Verbatim(_))));
    let mut ed = Editor::new(imported, StrikeConfig::default());
    ed.handle(InputEvent::Text(typed));
    if strike {
        ed.handle(InputEvent::StrikeWord);
    }
    let edited = ed.document();
    let markdown = export(edited);
    let back = import(&markdown);
    // Export is stable: what it writes is exported again as it is.
    prop_assert_eq!(&export(&back), &markdown);

    let [before @ .., Block::Verbatim(open), _] = &edited.blocks[..] else {
        unreachable!("the editor adds a paragraph after a verbatim block")
    };
    let mut expected = text_and_strikes(edited);
    let mut written = text_and_strikes(&back);
    // What came before is unchanged.
    prop_assert_eq!(
        &written[..before.len()],
        &expected[..before.len()],
        "{:?}",
        markdown
    );
    let Some(Kept::Verbatim(read)) = written.get(before.len()) else {
        return Err(TestCaseError::fail(format!(
            "no verbatim block in {markdown:?}"
        )));
    };
    let added = read
        .strip_prefix(open.as_str())
        .ok_or_else(|| TestCaseError::fail(format!("verbatim block changed: {markdown:?}")))?;

    if back.blocks.len() != edited.blocks.len() {
        // Swallowed: allowed only where export can't tell, and if it added no closer.
        prop_assert!(!must_stay_outside, "swallowed: {:?}", markdown);
        prop_assert!(
            added.starts_with("\n\n"),
            "closer didn't help: {:?}",
            markdown
        );
        return Ok(());
    }
    // At most a closing line was added, at the margin.
    if let Some(closer) = added.strip_prefix('\n') {
        prop_assert!(
            !closer.contains('\n') && !closer.starts_with([' ', '\t']),
            "{:?}",
            markdown
        );
    } else {
        prop_assert_eq!(added, "", "{:?}", markdown);
    }
    let last = before.len();
    expected.remove(last);
    written.remove(last);
    prop_assert_eq!(written, expected, "{:?}", markdown);
    Ok(())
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
    #![proptest_config(ProptestConfig {
        // Properties about what follows a verbatim block skip inputs that don't end in one.
        max_global_rejects: 1 << 20,
        ..ProptestConfig::with_cases(4096)
    })]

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
        let mut ed = editing(&src);
        // What is typed after a verbatim block is a property of its own, below.
        prop_assume!(ed.document().blocks.len() == 1);
        for (start, len) in strikes {
            let range = Range::new(Pos::new(0, start), Pos::new(0, start + len));
            ed.handle(InputEvent::StrikeRange(range));
        }
        if bold {
            ed.handle(InputEvent::ToggleBold);
        }
        ed.handle(InputEvent::Text(typed));
        prop_assume!(has_words(ed.document()));
        let markdown = export(ed.document());
        let back = import(&markdown);
        prop_assert_eq!(
            text_and_strikes(&back),
            text_and_strikes(ed.document()),
            "markdown: {:?}",
            markdown
        );
    }

    /// Where every block that can be left open starts a chunk at the margin, what is typed after
    /// it always stays outside.
    #[test]
    fn what_is_typed_after_a_block_left_open_stays_outside_it(
        chunks in prop::collection::vec(
            (
                prop::sample::select(vec![
                    "```", "````", "~~~", "```rust", " ```", "<!--", "<pre>", "<?", "<!X",
                    "text", "- item", "> quote",
                ]),
                // None of these opens anything.
                prop::collection::vec(
                    prop::sample::select(vec!["code", "  more", "-->", "</pre>", "?>", ">", "text"]),
                    0..3,
                ),
            ),
            1..4,
        ),
        typed in "[a *_~`<>!?:#-]{1,8}",
        strike in any::<bool>(),
    ) {
        let src = chunks
            .iter()
            .map(|(head, body)| [&[*head], &body[..]].concat().join("\n"))
            .collect::<Vec<_>>()
            .join("\n\n");
        typed_after(&src, typed, strike, true)?;
    }

    /// Anywhere else, export can't always tell whether a block is open. It may leave what is
    /// typed inside, but only adds a line to close a block when that keeps it outside.
    #[test]
    fn export_only_closes_a_block_where_that_keeps_what_follows_outside(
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
        typed_after(&lines.join("\n"), typed, strike, false)?;
    }

    /// Text and strikes also survive tokens no import makes, which a hand-edited `.typer` file
    /// can hold.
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
        // Only whitespace, it is written as an empty paragraph: as a whole file, a new document.
        prop_assume!(has_words(&doc));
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
