mod common;

use common::*;
use proptest::prelude::*;
use typer_core::format::{self, FormatError};
use typer_core::{Block, Document, Paragraph, Run, RunKind, Style, markdown};

const EXAMPLE: &str = "\
typer 1
    Chapter 1


The rain had stopped by the time she *reached* the station.
The platform was ~shining~ gleaming under the _lamps_.
she walked *home _alone* tonight_
prices: 2\\*3 = 6, snake\\_case, a \\` and a \\\\
See `[the docs](https://e.x)` and `a\\`b\\\\c\\nd`.
\\>| is not a verbatim line
>|# Heading
>|
>|- list
trailing spaces\x20\x20
";

fn example() -> Document {
    let both = Style {
        bold: true,
        italic: true,
        struck: false,
    };
    Document {
        blocks: vec![
            paragraph([Run::text("    Chapter 1", PLAIN)]),
            paragraph([]),
            paragraph([]),
            paragraph([
                Run::text("The rain had stopped by the time she ", PLAIN),
                Run::text("reached", BOLD),
                Run::text(" the station.", PLAIN),
            ]),
            paragraph([
                Run::text("The platform was ", PLAIN),
                Run::text("shining", STRUCK),
                Run::text(" gleaming under the ", PLAIN),
                Run::text("lamps", ITALIC),
                Run::text(".", PLAIN),
            ]),
            paragraph([
                Run::text("she walked ", PLAIN),
                Run::text("home ", BOLD),
                Run::text("alone", both),
                Run::text(" tonight", ITALIC),
            ]),
            paragraph([Run::text(
                "prices: 2*3 = 6, snake_case, a ` and a \\",
                PLAIN,
            )]),
            paragraph([
                Run::text("See ", PLAIN),
                Run::verbatim("[the docs](https://e.x)", PLAIN),
                Run::text(" and ", PLAIN),
                Run::verbatim("a`b\\c\nd", PLAIN),
                Run::text(".", PLAIN),
            ]),
            paragraph([Run::text(">| is not a verbatim line", PLAIN)]),
            Block::Verbatim("# Heading\n\n- list".into()),
            paragraph([Run::text("trailing spaces  ", PLAIN)]),
        ],
    }
}

#[test]
fn reads_and_writes_the_example_exactly() {
    assert_eq!(format::parse(EXAMPLE), Ok(example()));
    assert_eq!(format::serialize(&example()), EXAMPLE);
}

#[test]
fn empty_documents() {
    let empty = Document::default();
    assert_eq!(format::serialize(&empty), "typer 1\n");
    assert_eq!(format::parse("typer 1\n"), Ok(empty));
    let one_empty_paragraph = Document {
        blocks: vec![paragraph([])],
    };
    assert_eq!(format::serialize(&one_empty_paragraph), "typer 1\n\n");
    assert_eq!(format::parse("typer 1\n\n"), Ok(one_empty_paragraph));
}

#[test]
fn rejects_other_files() {
    assert_eq!(
        format::parse("Just some text\n"),
        Err(FormatError::NotATyperFile)
    );
}

#[test]
fn tokens_that_together_look_like_a_hard_break_stay_tokens() {
    let mut p = Paragraph::from_runs([Run::verbatim("\\", STRUCK), Run::verbatim("\n", STRUCK)]);
    assert!(p.runs().iter().all(|r| r.kind == RunKind::Verbatim));
    assert_eq!(p.runs().len(), 2, "merged, they would read as a hard break");
    assert_eq!(Paragraph::from_runs(p.runs().to_vec()), p);
    let saved = format::serialize(&Document {
        blocks: vec![Block::Paragraph(p.clone())],
    });
    assert_eq!(saved, "typer 1\n~`\\\\``\\n`~\n");
    assert_eq!(format::parse(&saved).unwrap().paragraph(0), Some(&p));

    // A strike that gives two tokens the same style must not merge them either.
    p = Paragraph::from_runs([Run::verbatim("\\", STRUCK), Run::verbatim("\n", PLAIN)]);
    p.strike(0..2);
    assert_eq!(p.runs().len(), 2);
    assert!(p.runs().iter().all(|r| r.style.struck));
}

#[test]
fn classic_mac_line_endings_are_refused() {
    let err = format::parse("typer 1\rzebra\rquokka\r").unwrap_err();
    assert_eq!(err, FormatError::CarriageReturnLineEndings);
    // Not the whole file, as a version number.
    assert!(!err.to_string().contains("zebra"));
    // A carriage return before the first line break is fine.
    assert!(format::parse("typer 1\r\r\nx\n").is_ok());
    // With `\n` line endings, a stray CR after the header is no reason to refuse the file.
    assert!(format::parse("typer 1\r \nabc\n").is_ok());
    assert_eq!(
        format::parse("typer 2\rx\ry"),
        Err(FormatError::UnsupportedVersion("2".into()))
    );
}

#[test]
fn windows_line_endings_are_read() {
    let expected = format::parse("typer 1\none\ntwo\n").unwrap();
    assert_eq!(format::parse("typer 1\r\none\r\ntwo\r\n"), Ok(expected));
    // A carriage return left at the end of a line used to be lost on the next save.
    for src in ["typer 1\na\r\r\n", "typer 1\na\r"] {
        let doc = format::parse(src).unwrap();
        assert_eq!(format::parse(&format::serialize(&doc)), Ok(doc), "{src:?}");
    }
}

#[test]
fn a_carriage_return_inside_a_line_stays_in_its_block() {
    let parse = |src: &str| format::parse(src).unwrap().blocks;
    // In text it is a space, so styles carry on over it.
    assert_eq!(
        parse("typer 1\n~struck\rstill struck~\n"),
        [paragraph([Run::text("struck still struck", STRUCK)])]
    );
    // In a token's or verbatim block's Markdown source it is a line ending.
    assert_eq!(
        parse("typer 1\n~`a\rb`~ c\n"),
        [paragraph([
            Run::verbatim("a\nb", STRUCK),
            Run::text(" c", PLAIN)
        ])]
    );
    assert_eq!(
        parse("typer 1\n>|code\rmore\n"),
        [Block::Verbatim("code\nmore".into())]
    );
    // Markdown import has always read a lone CR as a line ending, so it can't make one.
    let doc = markdown::import("~~one\rtwo~~");
    assert!(!format::serialize(&doc).contains('\r'));
}

#[test]
fn a_paragraph_never_holds_a_carriage_return() {
    let p = Paragraph::from_runs([Run::text("a\r# x", STRUCK), Run::verbatim("`b\rc`", PLAIN)]);
    assert_eq!(p.text(), "a # x`b\nc`");
    let doc = Document {
        blocks: vec![Block::Paragraph(p)],
    };
    // Written as one struck paragraph, not a line that reads as a heading.
    assert_eq!(markdown::export(&doc), "~~a # x~~`b\nc`\n");
    assert_eq!(markdown::import(&markdown::export(&doc)), doc);
}

#[test]
fn loading_many_split_tokens_takes_linear_time() {
    // Each pair of tokens would read as a hard break if merged, so the model splits them.
    let body = "`\\\\``\\n` ".repeat(250_000);
    let start = std::time::Instant::now();
    let doc = format::parse(&format!("typer 1\n{body}\n")).unwrap();
    assert_eq!(doc.paragraph(0).unwrap().runs().len(), 3 * 250_000);
    assert_within(start, "split tokens");
}

// ---- Property tests ----

/// Any characters except control characters, which typer never stores in text.
fn text() -> impl Strategy<Value = String> {
    "[a-z *_~`\\\\>|n\u{a0}é日😀]{1,8}"
}

fn run() -> impl Strategy<Value = Run> {
    prop_oneof![
        3 => (text(), style()).prop_map(|(t, s)| Run::text(t, s)),
        // Tokens may contain line breaks, backticks and backslashes.
        1 => ("[a-z `\\\\\n>|*_~]{1,8}", style()).prop_map(|(t, s)| Run::verbatim(t, s)),
        // The two halves of a hard break, as separate tokens.
        1 => (prop::sample::select(vec!["\\", "\n"]), style())
            .prop_map(|(t, s)| Run::verbatim(t, s)),
    ]
}

fn document() -> impl Strategy<Value = Document> {
    let block = prop_oneof![
        4 => prop::collection::vec(run(), 0..6).prop_map(|runs| Block::Paragraph(Paragraph::from_runs(runs))),
        1 => "[a-z #>|`*\\-\n ]{0,20}".prop_map(Block::Verbatim),
    ];
    // Adjacent verbatim blocks are written as one; documents never have two in a row.
    prop::collection::vec(block, 0..8).prop_map(|blocks| Document {
        blocks: merge_verbatim(blocks, "\n"),
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// Unlike Markdown, the native format is exact for every document.
    #[test]
    fn every_document_round_trips(doc in document()) {
        let saved = format::serialize(&doc);
        prop_assert_eq!(format::parse(&saved), Ok(doc), "saved: {:?}", saved);
    }

    #[test]
    fn reading_any_file_is_stable(body in "[a-z *_~`\\\\>|n\n\r]{0,40}") {
        let doc = format::parse(&format!("typer 1\n{body}")).unwrap();
        let saved = format::serialize(&doc);
        prop_assert_eq!(format::parse(&saved), Ok(doc), "saved: {:?}", saved);
    }

    #[test]
    fn anything_imported_round_trips(src in "[a *_~`\\\\\\[\\]()<>&;!\n\r\u{a0}-]{0,40}") {
        let doc = markdown::import(&src);
        let saved = format::serialize(&doc);
        prop_assert_eq!(format::parse(&saved), Ok(doc), "saved: {:?}", saved);
    }
}
