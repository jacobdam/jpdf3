//! Exact limit boundaries and error text of `Document::open` and its slice and buffer forms (#87,
//! audit 0001). Spec:
//! specs/cli/jpdf-cli.md (the CLI prints these messages, ops/judge/CONTRACT.md §1).

use jpdf_engine::{CHUNK, Document, EngineError, FileBytes, Limits};
use jpdf_testgen::{classic_pdf, minimal_pdf};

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

/// A store missing a chunk the open reads (ADR 0045 task 5, #1157): the walk's resolve of page
/// 4, in chunk 1, is `NeedData`, which the engine reports as not implemented until the supply
/// loop of task 9 (#1159) passes it on. (That no miss is kept, so no rebuild starts, is
/// `a_resolve_into_a_missing_chunk_is_need_data_and_the_rerun_matches` in jpdf-syntax.) Objects 3 and 5
/// are strings that put page 4 in chunk 1 and the table in chunk 3, so the `startxref` window
/// (the last 64 KiB) reads chunks 2 and 3 only. With every chunk held, `open` reads the file as
/// `open_slice` does.
#[test]
fn a_store_missing_a_chunk_the_open_reads_is_not_implemented_yet() {
    let string = |n: usize| {
        let mut s = b"(".to_vec();
        s.resize(n, b'x');
        s.push(b')');
        s
    };
    let objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec(),
        string(CHUNK),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>".to_vec(),
        string(CHUNK.saturating_mul(2)),
    ];
    let bodies: Vec<&[u8]> = objects.iter().map(Vec::as_slice).collect();
    let file = classic_pdf(&bodies, b"");
    let page = file.windows(7).position(|w| w == b"4 0 obj");
    assert_eq!(page.map(|at| at / CHUNK), Some(1));
    assert_eq!(file.len().saturating_sub(64 * 1024) / CHUNK, 2);
    let open = |missing: Option<usize>| {
        let len = u64::try_from(file.len()).expect("small");
        let mut store = FileBytes::new(len, &Limits::default()).expect("within the limit");
        for (i, chunk) in file.chunks(CHUNK).enumerate() {
            if Some(i) != missing {
                store.supply(i, chunk).expect("a new chunk");
            }
        }
        Document::open(store, &Limits::default()).map(|d| (d.page_count(), d.recovery()))
    };
    let whole =
        Document::open_slice(&file, &Limits::default()).map(|d| (d.page_count(), d.recovery()));
    assert_eq!(whole.as_ref().map(|(pages, _)| *pages), Ok(1));
    assert_eq!(open(None), whole);
    assert_eq!(
        open(Some(1)),
        Err(EngineError::Unsupported("reading a file in chunks"))
    );
}
