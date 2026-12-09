//! Exact limit boundaries and error text of `Document::open` and its slice and buffer forms (#87,
//! audit 0001). Spec:
//! specs/cli/jpdf-cli.md (the CLI prints these messages, ops/judge/CONTRACT.md §1).

use jpdf_engine::{Document, EngineError, FileBytes, Limits};
use jpdf_testgen::minimal_pdf;

/// `max_file_size` at the file's exact length opens; one byte less refuses it, through each entry
/// point. Each checks the size on the clamped limits before its store is used and again in
/// `XrefDocument::read`; `open_slice` and `open_vec` also check it as they build their store
/// (`FileBytes::whole`, `FileBytes::from_vec`). The checks give the same error, so the one-past
/// side can't tell which refused it, and the at-limit side shows that none is stricter than `>`.
#[test]
fn file_size_limit_is_exact() {
    let pdf = minimal_pdf(1);
    let at = |max_file_size| {
        let limits = Limits {
            max_file_size,
            ..Limits::default()
        };
        let slice = Document::open_slice(&pdf, &limits).map(|d| d.page_count());
        let vec = Document::open_vec(pdf.clone(), &limits).map(|d| d.page_count());
        let store = FileBytes::whole(&pdf, &Limits::default()).expect("a store");
        let open = Document::open(store, &limits).map(|d| d.page_count());
        [slice, vec, open]
    };
    assert_eq!(at(pdf.len()), [Ok(1), Ok(1), Ok(1)]);
    let refused = Err(EngineError::LimitExceeded("file size"));
    assert_eq!(
        at(pdf.len().saturating_sub(1)),
        [refused.clone(), refused.clone(), refused]
    );
}

/// `max_xref_entries` at its exact boundary on a one-page PDF that opens: its table has 4
/// entries (the free head, the catalog, the page tree and the page), so a limit of 4 opens it
/// and 3 refuses it.
#[test]
fn xref_entry_limit_is_exact_on_a_document_that_opens() {
    let pdf = minimal_pdf(1);
    let at = |max_xref_entries| {
        let limits = Limits {
            max_xref_entries,
            ..Limits::default()
        };
        Document::open_slice(&pdf, &limits).map(|d| d.page_count())
    };
    assert_eq!(at(4), Ok(1));
    assert_eq!(
        at(3),
        Err(EngineError::LimitExceeded("cross-reference entries"))
    );
}

#[test]
fn display_text_of_every_variant() {
    let cases = [
        (
            EngineError::Malformed {
                what: "bad xref",
                offset: Some(12),
            },
            "malformed PDF: bad xref at byte 12",
        ),
        (
            EngineError::Malformed {
                what: "bad kid",
                offset: None,
            },
            "malformed PDF: bad kid",
        ),
        (EngineError::LimitExceeded("pages"), "limit exceeded: pages"),
        (
            EngineError::Unsupported("nested page trees"),
            "not implemented: nested page trees",
        ),
    ];
    for (e, text) in cases {
        assert_eq!(e.to_string(), text, "{e:?}");
    }
}

/// The message a real failure prints, end to end: an empty file has no `startxref`.
#[test]
fn open_error_text_names_the_offset() {
    let e = Document::open_slice(b"", &Limits::default()).map(|d| d.page_count());
    assert_eq!(
        e.map_err(|e| e.to_string()),
        Err("malformed PDF: startxref not found at byte 0".to_string())
    );
}
