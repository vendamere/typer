mod common;

use common::*;
use proptest::prelude::*;
use typer_core::format::{self, FormatError};
use typer_core::{Block, Document, Paragraph, Run, Style};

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
    fn reading_any_file_is_stable(body in "[a-z *_~`\\\\>|n\n]{0,40}") {
        let doc = format::parse(&format!("typer 1\n{body}")).unwrap();
        let saved = format::serialize(&doc);
        prop_assert_eq!(format::parse(&saved), Ok(doc), "saved: {:?}", saved);
    }
}
