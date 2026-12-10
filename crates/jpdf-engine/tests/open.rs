//! `Document::open` on generated files. Spec: specs/cli/jpdf-cli.md.

use jpdf_engine::{Document, EngineError, FileBytes, Limits, RebuildCause};
use jpdf_testgen::{Revision, minimal_pdf, page_tree, write_revision};

/// Writes `objects` (numbered from `first_num`) followed by a classic xref table and trailer,
/// through `jpdf_testgen::write_revision`. Returns the file and the xref offset.
fn build<T: AsRef<[u8]>>(
    prefix: &[u8],
    first_num: usize,
    objects: &[T],
    trailer_extra: &str,
) -> (Vec<u8>, usize) {
    let mut out = prefix.to_vec();
    let bodies: Vec<&[u8]> = objects.iter().map(AsRef::as_ref).collect();
    let xref_at = write_revision(
        &mut out,
        &Revision {
            first_num,
            objects: &bodies,
            size: first_num.saturating_add(objects.len()),
            prev: None,
            trailer_extra: trailer_extra.as_bytes(),
        },
    );
    (out, xref_at)
}

/// Opens `bytes` through each entry point (`open_slice`, `open_vec`, and `open` of a store with
/// every chunk), which must agree, and returns the page count and the limits the document keeps.
/// The store is built under the default limits, so only `open` itself clamps `limits`.
fn each_open(bytes: &[u8], limits: &Limits) -> Result<(usize, Limits), EngineError> {
    let read = |d: Document| (d.page_count(), d.limits().clone());
    let slice = Document::open_slice(bytes, limits).map(read);
    let vec = Document::open_vec(bytes.to_vec(), limits).map(read);
    let open = FileBytes::whole(bytes, &Limits::default())
        .map_err(EngineError::from)
        .and_then(|store| Document::open(store, limits))
        .map(read);
    assert_eq!(vec, slice, "open_vec");
    assert_eq!(open, slice, "open");
    slice
}

fn open(bytes: &[u8]) -> Result<usize, EngineError> {
    Document::open_slice(bytes, &Limits::default()).map(|d| d.page_count())
}

/// The page count and the rebuild's cause (ADR 0021 point 2; specs/core/rebuild.md).
fn open_cause(bytes: &[u8]) -> Result<(usize, Option<RebuildCause>), EngineError> {
    Document::open_slice(bytes, &Limits::default())
        .map(|d| (d.page_count(), d.recovery().rebuild()))
}

#[test]
fn counts_pages_of_minimal_files() {
    for n in [0, 1, 3, 50] {
        assert_eq!(open(&minimal_pdf(n)), Ok(n), "{n} pages");
    }
}

#[test]
fn follows_prev_into_older_sections() {
    let (mut file, first_xref) = build(b"%PDF-1.7\n", 1, &page_tree(1), "");
    // Incremental update (ISO 32000-2 §7.5.6): redefine object 2 with two kids, add page 4.
    let update = [
        (2, "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>"),
        (4, "<< /Type /Page /Parent 2 0 R >>"),
    ];
    let mut tail: Vec<u8> = Vec::new();
    let mut offsets = Vec::new();
    for (num, body) in update {
        offsets.push((num, file.len() + tail.len()));
        tail.extend(format!("{num} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let xref_at = file.len() + tail.len();
    tail.extend(b"xref\n");
    for (num, o) in offsets {
        tail.extend(format!("{num} 1\n{o:010} 00000 n\r\n").as_bytes());
    }
    tail.extend(
        format!(
            "trailer\n<< /Size 5 /Root 1 0 R /Prev {first_xref} >>\nstartxref\n{xref_at}\n%%EOF\n"
        )
        .as_bytes(),
    );
    file.extend(tail);
    assert_eq!(open(&file), Ok(2));
}

/// A `/Prev` loop was `Malformed` until #1032; it now starts the rebuild, which finds the
/// catalog the trailer names (ADR 0021 point 2).
#[test]
fn prev_loop_starts_the_rebuild() {
    // The xref offset does not depend on the trailer, so build once to learn it, then point
    // /Prev back at the same section.
    let (_, xref_at) = build(b"%PDF-1.7\n", 1, &page_tree(1), "");
    let (looped, _) = build(b"%PDF-1.7\n", 1, &page_tree(1), &format!("/Prev {xref_at}"));
    assert_eq!(open_cause(&looped), Ok((1, Some(RebuildCause::PrevLoop))));
}

#[test]
fn unsupported_structures_are_reported_as_unsupported() {
    let (enc, _) = build(b"%PDF-1.7\n", 1, &page_tree(1), "/Encrypt 9 0 R");
    assert_eq!(
        open(&enc),
        Err(EngineError::Unsupported("encrypted documents"))
    );

    let nested = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Pages /Parent 2 0 R /Kids [4 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 3 0 R >>".to_string(),
    ];
    let (nested, _) = build(b"%PDF-1.7\n", 1, &nested, "");
    assert_eq!(
        open(&nested),
        Err(EngineError::Unsupported("nested page trees"))
    );
}

/// #558: a trailer entry whose value is `null` is no entry (ISO 32000-2 §7.3.7). A duplicate
/// key is read by its last entry, null or not (P22, #976; before it, the first entry won, so
/// the all-null duplicates and `/Encrypt 9 0 R /Encrypt null` were refused). A `/Prev` that is
/// not an integer was `Malformed` until #1032; it is a section that fails to parse, so it now
/// starts the rebuild, whose view has the same one page (ADR 0021 point 2).
#[test]
fn null_trailer_values_are_no_entry() {
    let enc = Err(EngineError::Unsupported("encrypted documents"));
    let not_int = Ok((1, Some(RebuildCause::BadSection)));
    for (extra, expected) in [
        ("/Encrypt null", Ok((1, None))),
        ("/Prev null", Ok((1, None))),
        ("/Encrypt null /Prev null", Ok((1, None))),
        // A duplicate whose last entry is null is no entry, all-null ones included (R4.1).
        ("/Encrypt null /Encrypt null", Ok((1, None))),
        ("/Prev null /Prev null", Ok((1, None))),
        ("/Encrypt 9 0 R /Encrypt null", Ok((1, None))),
        ("/Prev (x) /Prev null", Ok((1, None))),
        // Near misses: a non-null value is still an entry, last or alone.
        ("/Encrypt << >>", enc.clone()),
        ("/Encrypt null /Encrypt 9 0 R", enc),
        ("/Prev (x)", not_int.clone()),
        ("/Prev null /Prev (x)", not_int),
    ] {
        let (file, _) = build(b"%PDF-1.7\n", 1, &page_tree(1), extra);
        assert_eq!(open_cause(&file), expected, "{extra}");
    }
}

/// #558 (S3.1), P22 (#976): outside the trailer, a duplicate key is read by its last entry, as
/// qpdf, mutool and pdfinfo read it (before #976, the first, so `/Kids null /Kids [3 0 R]` was
/// "page tree /Kids is not an array"); a last null is no entry.
#[test]
fn a_duplicate_key_reads_as_its_last_entry() {
    let tree = |kids: &str| {
        [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!("<< /Type /Pages {kids} /Count 1 >>"),
            "<< /Type /Page /Parent 2 0 R >>".to_string(),
        ]
    };
    let (dup, _) = build(b"%PDF-1.7\n", 1, &tree("/Kids null /Kids [3 0 R]"), "");
    assert_eq!(open(&dup), Ok(1));
    let (dup, _) = build(b"%PDF-1.7\n", 1, &tree("/Kids [3 0 R] /Kids null"), "");
    assert_eq!(
        open(&dup),
        Err(EngineError::Malformed {
            what: "page tree /Kids is not an array",
            offset: None,
        })
    );
    let catalog = [
        "<< /Type /Catalog /Pages null /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R >>".to_string(),
    ];
    let (dup, _) = build(b"%PDF-1.7\n", 1, &catalog, "");
    assert_eq!(open(&dup), Ok(1));
    let catalog = [
        "<< /Type /Catalog /Pages 2 0 R /Pages null >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R >>".to_string(),
    ];
    let (dup, _) = build(b"%PDF-1.7\n", 1, &catalog, "");
    assert_eq!(
        open(&dup),
        Err(EngineError::Malformed {
            what: "catalog /Pages is not a reference",
            offset: None,
        })
    );
    // A kid's /Type and an untyped kid's /Kids: a last null leaves the kid an untyped page, and
    // a last value is the kid's (a node, which the flat walk doesn't read).
    let kid = |entries: &str| {
        [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            format!("<< {entries} /Parent 2 0 R >>"),
        ]
    };
    let nested = Err(EngineError::Unsupported("nested page trees"));
    for (entries, want) in [
        ("/Type /Pages /Type null", Ok(1)),
        ("/Kids [4 0 R] /Kids null", Ok(1)),
        ("/Type null /Type /Pages", nested.clone()),
        ("/Kids null /Kids [4 0 R]", nested.clone()),
    ] {
        let (dup, _) = build(b"%PDF-1.7\n", 1, &kid(entries), "");
        assert_eq!(open(&dup), want, "{entries}");
    }
    // The object at startxref: a /Type whose last entry is /XRef is a cross-reference stream
    // (read as one, it fails at its missing /W), one whose last entry is null is not.
    let at_startxref = |types: &str| {
        format!("%PDF-1.7\n1 0 obj << {types} /Size 1 >> stream\nendstream\nendobj\nstartxref\n9\n%%EOF\n")
            .into_bytes()
    };
    assert_eq!(
        open(&at_startxref("/Type null /Type /XRef")),
        Err(EngineError::Malformed {
            what: "invalid /W in cross-reference stream",
            offset: Some(9),
        })
    );
    assert_eq!(
        open(&at_startxref("/Type /XRef /Type null")),
        Err(EngineError::Malformed {
            what: "expected 'xref'",
            offset: Some(9),
        })
    );
}

/// #558: an older trailer's `/Encrypt null` and the newest trailer's `/Prev null` are no entry
/// either; a repeated `/Prev` is read by its last entry (P22, #976; before it, a null `/Prev`
/// before a non-null one was "not an integer", and a non-null one before a null was followed).
#[test]
fn null_values_in_update_trailers() {
    let (base, first_xref) = build(b"%PDF-1.7\n", 1, &page_tree(1), "/Encrypt null");
    let (encrypted, enc_xref) = build(b"%PDF-1.7\n", 1, &page_tree(1), "/Encrypt 9 0 R");
    let update_of = |base: &[u8], trailer: &str| {
        let mut out = base.to_vec();
        let page_at = out.len();
        out.extend(b"4 0 obj\n<< /Type /Page /Parent 2 0 R >>\nendobj\n");
        let pages_at = out.len();
        out.extend(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>\nendobj\n");
        let xref_at = out.len();
        out.extend(
            format!("xref\n2 1\n{pages_at:010} 00000 n\r\n4 1\n{page_at:010} 00000 n\r\n")
                .as_bytes(),
        );
        out.extend(
            format!("trailer\n<< /Size 5 {trailer} >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
        );
        out
    };
    let update = |trailer: &str| update_of(&base, trailer);
    // The older section is read: the catalog (object 1) is only there, and it makes the
    // update's /Pages count 2 pages. The update names /Root itself: since ADR 0039 point 3 an
    // older trailer's /Root is not read.
    assert_eq!(
        open(&update(&format!("/Root 1 0 R /Prev {first_xref}"))),
        Ok(2)
    );
    // A repeated `/Prev` is read by its last entry (P22, #976): an integer last is followed,
    // with no rebuild (before #976, the null first was "not an integer", which since #1032
    // started the rebuild); a null last ends the chain, so object 1, only in the base
    // section, is not in the table.
    assert_eq!(
        open_cause(&update(&format!(
            "/Root 1 0 R /Prev null /Prev {first_xref}"
        ))),
        Ok((2, None))
    );
    assert_eq!(
        open(&update(&format!(
            "/Root 1 0 R /Prev {first_xref} /Prev null"
        ))),
        Err(EngineError::Malformed {
            what: "catalog is not a dictionary",
            offset: None,
        })
    );
    // Near miss: /Prev null alone ends the chain, so the update has no /Root.
    assert_eq!(
        open(&update("/Prev null")),
        Err(EngineError::Malformed {
            what: "trailer /Root is not a reference",
            offset: None,
        })
    );
    // #861 (owner ruling on #842, option 1; ADR 0022 point 5): a newer /Encrypt null in a
    // trailer with its own /Root makes the document unencrypted from that revision, as qpdf,
    // mutool and pdfinfo read it; the older section is still read, so its page counts. This
    // was exit 3 before #861 (S1.3 of PR #740 pinned the refusal).
    assert_eq!(
        open(&update_of(
            &encrypted,
            &format!("/Root 1 0 R /Encrypt null /Prev {enc_xref}")
        )),
        Ok(2)
    );
    // Without its own /Root the engines split (qpdf and mutool find no /Root; pdfinfo opens
    // this file, whose /Encrypt points at no object, but reads a real older /Encrypt in the
    // engine table), so the null decides nothing and the older /Encrypt is refused.
    assert_eq!(
        open(&update_of(
            &encrypted,
            &format!("/Encrypt null /Prev {enc_xref}")
        )),
        Err(EngineError::Unsupported("encrypted documents"))
    );
    // #869 (owner ruling, option 1; ADR 0022 point 5): an update without /Encrypt, with its
    // own /Root, makes the document unencrypted the same way, as the three engines read it.
    assert_eq!(
        open(&update_of(
            &encrypted,
            &format!("/Root 1 0 R /Prev {enc_xref}")
        )),
        Ok(2)
    );
    // Near misses: without its own /Root that update decides nothing, so the older /Encrypt
    // is refused, and a newer /Encrypt over an older null is still refused.
    let enc = Err(EngineError::Unsupported("encrypted documents"));
    assert_eq!(
        open(&update_of(&encrypted, &format!("/Prev {enc_xref}"))),
        enc
    );
    assert_eq!(
        open(&update(&format!(
            "/Root 1 0 R /Encrypt 9 0 R /Prev {first_xref}"
        ))),
        enc
    );
}

#[test]
fn inconsistent_page_trees_are_malformed() {
    let duplicate_kid = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R 3 0 R] /Count 2 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R >>".to_string(),
    ];
    let self_kid = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [2 0 R] /Count 1 >>".to_string(),
    ];
    let missing_kid = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [7 0 R] /Count 1 >>".to_string(),
    ];
    for objs in [&duplicate_kid[..], &self_kid[..], &missing_kid[..]] {
        let (pdf, _) = build(b"%PDF-1.7\n", 1, objs, "");
        assert!(
            matches!(open(&pdf), Err(EngineError::Malformed { .. })),
            "{objs:?}"
        );
    }
}

#[test]
fn wrong_count_is_read_leniently() {
    // ISO 32000-2 §7.7.3.2 says /Count must match; real files get it wrong (CONSTITUTION 17).
    let wrong_count = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 2 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R >>".to_string(),
    ];
    let (pdf, _) = build(b"%PDF-1.7\n", 1, &wrong_count, "");
    assert_eq!(open(&pdf), Ok(1));
}

#[test]
fn deep_nesting_and_huge_numbers_in_objects() {
    let deep = format!(
        "<< /Type /Catalog /Pages 2 0 R /X {}{} >>",
        "[".repeat(300),
        "]".repeat(300)
    );
    let objs = [deep, "<< /Type /Pages /Kids [] /Count 0 >>".to_string()];
    let (pdf, _) = build(b"%PDF-1.7\n", 1, &objs, "");
    assert_eq!(open(&pdf), Err(EngineError::LimitExceeded("nesting depth")));

    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [] /Count 99999999999999999999 >>".to_string(),
    ];
    let (pdf, _) = build(b"%PDF-1.7\n", 1, &objs, "");
    assert!(matches!(open(&pdf), Err(EngineError::Malformed { .. })));
}

/// Each page object hides the next one inside a literal string, so resolving every kid would
/// rescan the rest of the file (quadratic). The second kid starts inside the first one's span,
/// so it is rejected as overlapping before any rescan. Since #999 that entry is a missed entry
/// (specs/core/rebuild.md item 1): the scan rebuilds the view once, where the hidden kids are
/// no definitions, so the second kid is null. At this size the whole open (the chain read, the
/// walk, the scan and the second walk) answers at 3 bytes lexed per byte of the file; 2 is the
/// limit.
#[test]
fn objects_nested_in_strings_are_rejected_as_overlapping() {
    let pages = 2000;
    let header = b"%PDF-1.7\n".to_vec();
    let catalog = "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n";
    let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", i + 3)).collect();
    let tree = format!(
        "2 0 obj << /Type /Pages /Kids [{}] /Count {pages} >> endobj\n",
        kids.join(" ")
    );
    let mut file = header;
    let mut offsets = vec![file.len()];
    file.extend(catalog.as_bytes());
    offsets.push(file.len());
    file.extend(tree.as_bytes());
    for i in 0..pages {
        offsets.push(file.len());
        file.extend(format!("{} 0 obj << /Type /Page /S (", i + 3).as_bytes());
    }
    for _ in 0..pages {
        file.extend(b") >> endobj ");
    }
    let xref_at = file.len();
    file.extend(format!("\nxref\n0 {}\n0000000000 65535 f\r\n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        file.extend(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    file.extend(
        format!(
            "trailer << /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            offsets.len() + 1,
            xref_at + 1
        )
        .as_bytes(),
    );
    assert_eq!(open_within(&file, 3), Err(NULL_KID));
    assert_eq!(open_within(&file, 2), Err(LEXED));
}

/// Each trailer's /Prev points to a section hidden inside its own string, so every section
/// would rescan the rest of the file. The second section starts inside the first one's span.
#[test]
fn overlapping_prev_sections_are_rejected() {
    let sections = 1000;
    let mut file = b"%PDF-1.7\n".to_vec();
    let start = file.len();
    let mut offsets = Vec::new();
    let mut at = start;
    let opening = |next: usize| format!("xref\n0 0\ntrailer << /Root 1 0 R /Prev {next:010} /S (");
    for _ in 0..sections {
        offsets.push(at);
        at += opening(0).len();
    }
    for (i, _) in offsets.iter().enumerate() {
        let next = offsets.get(i + 1).copied().unwrap_or(start);
        file.extend(opening(next).as_bytes());
    }
    file.extend(vec![b'x'; 200_000]);
    for _ in 0..sections {
        file.extend(b") >> ");
    }
    file.extend(format!("\nstartxref\n{start}\n%%EOF\n").as_bytes());
    assert_eq!(
        open(&file),
        Err(EngineError::Malformed {
            what: "cross-reference sections overlap",
            offset: Some(offsets[1]),
        })
    );
}

#[test]
fn file_size_limit_is_enforced() {
    let pdf = minimal_pdf(1);
    let limits = Limits {
        max_file_size: pdf.len() - 1,
        ..Limits::default()
    };
    assert_eq!(
        Document::open_slice(&pdf, &limits).map(|d| d.page_count()),
        Err(EngineError::LimitExceeded("file size"))
    );
}

/// At the page limit the document opens; `page_limit_is_enforced` is the one-past side.
#[test]
fn page_limit_boundary_opens_at_the_limit() {
    let limits = Limits {
        max_pages: 5,
        ..Limits::default()
    };
    assert_eq!(
        Document::open_slice(&minimal_pdf(5), &limits).map(|d| d.page_count()),
        Ok(5)
    );
}

#[test]
fn page_limit_is_enforced() {
    let pdf = minimal_pdf(5);
    let limits = Limits {
        max_pages: 4,
        ..Limits::default()
    };
    assert_eq!(
        Document::open_slice(&pdf, &limits).map(|d| d.page_count()),
        Err(EngineError::LimitExceeded("pages"))
    );
}

/// A catalog holding `arrays` nested arrays.
fn nested_pdf(arrays: usize) -> Vec<u8> {
    let deep = format!(
        "<< /Type /Catalog /Pages 2 0 R /X {}{} >>",
        "[".repeat(arrays),
        "]".repeat(arrays)
    );
    let objs = [deep, "<< /Type /Pages /Kids [] /Count 0 >>".to_string()];
    build(b"%PDF-1.7\n", 1, &objs, "").0
}

/// Limits may come from Swift or JS. A depth of 10^7 must not reach the recursive parser: on
/// the old code 100,000 nested arrays overflowed the stack and aborted the test process.
#[test]
fn caller_limits_cannot_loosen_the_defaults() {
    let loose = Limits {
        max_nesting_depth: 10_000_000,
        max_objects_per_parse: usize::MAX,
        lex_budget_factor: usize::MAX,
        ..Limits::default()
    };
    // The document keeps the clamped limits for later operations.
    let doc = each_open(&minimal_pdf(1), &loose).map_err(|e| e.to_string());
    assert_eq!(doc.map(|(_, limits)| limits), Ok(Limits::default()));
    assert_eq!(
        each_open(&nested_pdf(100_000), &loose).map(|(pages, _)| pages),
        Err(EngineError::LimitExceeded("nesting depth"))
    );
    // Exact boundary with the loose limits: the catalog dictionary is level 1, so 255 arrays
    // reach the default depth of 256 and open; one more is refused.
    let default_depth = Limits::default().max_nesting_depth;
    assert_eq!(
        each_open(&nested_pdf(default_depth - 1), &loose).map(|(pages, _)| pages),
        Ok(0)
    );
    assert_eq!(
        each_open(&nested_pdf(default_depth), &loose).map(|(pages, _)| pages),
        Err(EngineError::LimitExceeded("nesting depth"))
    );
}

/// The base file plus `updates` incremental sections, each re-pointing object 1 at the original
/// catalog, chained by `/Prev`: `updates + 1` cross-reference sections in total.
fn prev_chain_pdf(updates: usize) -> Vec<u8> {
    let prefix = b"%PDF-1.7\n";
    let (mut file, mut prev) = build(prefix, 1, &page_tree(1), "");
    for _ in 0..updates {
        let xref_at = file.len();
        file.extend(
            format!(
                "xref\n1 1\n{:010} 00000 n\r\ntrailer\n<< /Size 4 /Root 1 0 R /Prev {prev} >>\nstartxref\n{xref_at}\n%%EOF\n",
                prefix.len()
            )
            .as_bytes(),
        );
        prev = xref_at;
    }
    file
}

/// A second clamped field, end to end: the caller's `max_xref_sections` can't exceed the
/// default either, so `open` passes the defaults as the ceiling for more than the depth.
#[test]
fn caller_xref_section_limit_is_clamped() {
    let loose = Limits {
        max_xref_sections: usize::MAX,
        ..Limits::default()
    };
    let max = Limits::default().max_xref_sections;
    assert_eq!(
        each_open(&prev_chain_pdf(max - 1), &loose).map(|(pages, _)| pages),
        Ok(1)
    );
    assert_eq!(
        each_open(&prev_chain_pdf(max), &loose).map(|(pages, _)| pages),
        Err(EngineError::LimitExceeded("cross-reference sections"))
    );
}

/// Clamping keeps tighter caller limits: a depth below the default still binds.
#[test]
fn caller_limits_can_tighten_the_defaults() {
    let tight = Limits {
        max_nesting_depth: 11,
        ..Limits::default()
    };
    assert_eq!(
        each_open(&nested_pdf(10), &tight).map(|(pages, _)| pages),
        Ok(0)
    );
    // The document keeps the tighter limits, not the defaults.
    let kept = each_open(&nested_pdf(10), &tight).map(|(_, limits)| limits);
    assert_eq!(kept, Ok(tight.clone()));
    assert_eq!(
        each_open(&nested_pdf(11), &tight).map(|(pages, _)| pages),
        Err(EngineError::LimitExceeded("nesting depth"))
    );
}

#[test]
fn empty_and_garbage_input_are_errors() {
    assert!(open(b"").is_err());
    assert!(open(b"%PDF-1.7\n").is_err());
    assert!(open(&[0xFF; 4096]).is_err());
    assert!(open(b"startxref\n0\n%%EOF").is_err());
}

/// Deterministic xorshift64* generator (no `proptest` admitted yet; see #16).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        let n = u64::try_from(n).unwrap_or(u64::MAX);
        usize::try_from(self.next().checked_rem(n).unwrap_or(0)).unwrap_or(0)
    }
}

const TOKENS: &[&[u8]] = &[
    b"<<",
    b">>",
    b"[",
    b"]",
    b"(",
    b")",
    b"<",
    b">",
    b"/",
    b"%",
    b"\\",
    b"#",
    b" ",
    b"\n",
    b"\r",
    b"0",
    b"1",
    b"9",
    b"-",
    b".",
    b"R",
    b"obj",
    b"endobj",
    b"xref",
    b"trailer",
    b"startxref",
    b"/Root",
    b"/Pages",
    b"/Kids",
    b"/Count",
    b"/Type",
    b"/Page",
    b"/Prev",
    b"0000000000",
    b"n",
    b"f",
];

#[test]
fn random_and_mutated_input_never_panics() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    // Random token soup ending in a plausible startxref.
    for _ in 0..3000 {
        let mut buf = Vec::new();
        for _ in 0..rng.below(200) {
            buf.extend(TOKENS[rng.below(TOKENS.len())]);
        }
        buf.extend(format!("startxref\n{}\n%%EOF", rng.below(buf.len() + 2)).as_bytes());
        let _ = open(&buf);
    }
    // Raw random bytes.
    for _ in 0..1000 {
        let buf: Vec<u8> = (0..rng.below(2048))
            .map(|_| u8::try_from(rng.next() >> 56).unwrap_or(0))
            .collect();
        let _ = open(&buf);
    }
    // Every truncation and many mutations of a valid file.
    let valid = minimal_pdf(3);
    for cut in 0..valid.len() {
        let _ = open(&valid[..cut]);
    }
    for _ in 0..5000 {
        let mut buf = valid.clone();
        for _ in 0..=rng.below(8) {
            let i = rng.below(buf.len());
            match rng.below(3) {
                0 => buf[i] ^= 1 << rng.below(8),
                1 => buf[i] = TOKENS[rng.below(TOKENS.len())][0],
                _ => {
                    let tok = TOKENS[rng.below(TOKENS.len())];
                    buf.splice(i..i, tok.iter().copied());
                }
            }
        }
        let _ = open(&buf);
    }
}

/// A large legitimate file (no overlapping objects) stays inside the default `4 × size`
/// budget. Reference look-ahead re-reads up to two tokens after each integer, so integer-heavy
/// arrays cost up to about 3× their size: they must fit in 3× with no slack.
#[test]
fn large_valid_files_fit_the_lexing_budget() {
    assert_eq!(open(&minimal_pdf(100_000)), Ok(100_000));
    let numbers: Vec<String> = (0..200_000).map(|i| i.to_string()).collect();
    let objs = [
        format!(
            "<< /Type /Catalog /Pages 2 0 R /Big [{}] >>",
            numbers.join(" ")
        ),
        "<< /Type /Pages /Kids [] /Count 0 >>".to_string(),
    ];
    let (pdf, _) = build(b"%PDF-1.7\n", 1, &objs, "");
    let tight = Limits {
        lex_budget_factor: 3,
        lex_budget_slack: 0,
        ..Limits::default()
    };
    assert_eq!(
        Document::open_slice(&pdf, &tight).map(|d| d.page_count()),
        Ok(0)
    );
}

/// Kid headers hidden on one comment line all share the body that follows, so every kid would
/// re-parse the same expensive dictionary. Overlapping objects are rejected instead: since #999
/// the second kid's entry is a missed entry, the rebuilt view has no definition of it (its
/// header is in a comment). At this size the whole open answers at 3 bytes lexed per byte of
/// the file; 2 is the limit.
#[test]
fn overlapping_objects_sharing_one_body_are_rejected() {
    let kids = 50;
    let mut file = b"%PDF-1.7\n".to_vec();
    let mut offsets = vec![file.len()];
    file.extend(b"1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n");
    offsets.push(file.len());
    let refs: Vec<String> = (0..kids).map(|i| format!("{} 0 R", i + 3)).collect();
    file.extend(
        format!(
            "2 0 obj << /Type /Pages /Kids [{}] >> endobj\n%",
            refs.join(" ")
        )
        .as_bytes(),
    );
    for i in 0..kids {
        offsets.push(file.len());
        file.extend(format!("{} 0 obj << /Type /Page %", i + 3).as_bytes());
    }
    file.extend(b"\n");
    for _ in 0..10_000 {
        file.extend(b"/a 1 ");
    }
    file.extend(b">> endobj\n");
    let xref_at = file.len();
    file.extend(format!("xref\n0 {}\n0000000000 65535 f\r\n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        file.extend(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    file.extend(
        format!(
            "trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
            offsets.len() + 1
        )
        .as_bytes(),
    );
    assert_eq!(open_within(&file, 3), Err(NULL_KID));
    assert_eq!(open_within(&file, 2), Err(LEXED));
}

const NULL_KID: EngineError = EngineError::Malformed {
    what: "page tree kid is not a dictionary",
    offset: None,
};

const LEXED: EngineError = EngineError::LimitExceeded("bytes lexed per job");

/// The open of `file` with a lexing budget of `factor` bytes per byte of it, no slack.
fn open_within(file: &[u8], factor: usize) -> Result<usize, EngineError> {
    let limits = Limits {
        lex_budget_factor: factor,
        lex_budget_slack: 0,
        ..Limits::default()
    };
    Document::open_slice(file, &limits).map(|d| d.page_count())
}

/// The only page's entry at an offset past `u32` stays in use (#999): the walk's resolve finds
/// no object there, which starts the rebuild, and the scan finds the page.
#[test]
fn out_of_range_xref_offset_starts_the_rebuild() {
    let mut bad = minimal_pdf(1);
    let marker = b" 00000 n\r\n";
    let entry_at = bad
        .windows(marker.len())
        .rposition(|w| w == marker)
        .unwrap()
        - 10;
    bad[entry_at..entry_at + 10].copy_from_slice(b"9999999999");
    assert_eq!(open_cause(&bad), Ok((1, Some(RebuildCause::UsedEntry))));
}

/// ADR 0039 point 3 (which reverses #78's `/Root` item): an incremental update whose trailer has
/// no `/Root` reference (absent, `null`, an integer, a direct dictionary) is refused with the
/// error of a chain with no `/Root` (qpdf and mutool find no `/Root` in all but the direct
/// dictionary, which they read as the catalog, not the older trailer's); only `/Size` still comes
/// from the older trailer. Before ADR 0039 this test was
/// `update_trailer_without_root_uses_the_older_root` and these updates opened as 2 pages.
#[test]
fn update_trailer_without_root_is_refused() {
    let (mut file, first_xref) = build(b"%PDF-1.7\n", 1, &page_tree(1), "");
    let update = |file: &[u8], trailer: &str| {
        let mut out = file.to_vec();
        let page_at = out.len();
        out.extend(b"4 0 obj\n<< /Type /Page /Parent 2 0 R >>\nendobj\n");
        let pages_at = out.len();
        out.extend(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>\nendobj\n");
        let xref_at = out.len();
        out.extend(
            format!("xref\n2 1\n{pages_at:010} 00000 n\r\n4 1\n{page_at:010} 00000 n\r\n")
                .as_bytes(),
        );
        out.extend(
            format!("trailer\n<< {trailer} /Prev {first_xref} >>\nstartxref\n{xref_at}\n%%EOF\n")
                .as_bytes(),
        );
        out
    };
    let refused = Err(EngineError::Malformed {
        what: "trailer /Root is not a reference",
        offset: None,
    });
    for trailer in [
        "/Size 5",
        "",
        "/Size 5 /Root 9",
        "/Size 5 /Root null",
        "/Size 5 /Root << /Type /Catalog /Pages 2 0 R >>",
    ] {
        assert_eq!(open(&update(&file, trailer)), refused, "{trailer}");
    }
    // The update's own /Root opens it; the /Size half of #78 stays: an update without /Size
    // takes the older trailer's.
    assert_eq!(open(&update(&file, "/Size 5 /Root 1 0 R")), Ok(2));
    assert_eq!(open(&update(&file, "/Root 1 0 R")), Ok(2));
    // Near miss: no trailer in the chain has a usable /Root.
    let (no_root, _) = build(b"%PDF-1.7\n", 1, &page_tree(1), "");
    let no_root = String::from_utf8_lossy(&no_root).replace("/Root 1 0 R", "/Root 1    ");
    file = no_root.into_bytes();
    assert_eq!(open(&update(&file, "/Size 5")), refused);
    // Its update with its own /Root opens: the older trailer's /Root is not read at all.
    assert_eq!(open(&update(&file, "/Size 5 /Root 1 0 R")), Ok(2));
}

/// #78: a page tree kid without a `/Type` name is a page unless it has `/Kids`; a wrong name is
/// still malformed.
#[test]
fn kid_without_type_is_inferred_from_its_shape() {
    let with_kid = |kid: &str| {
        let objs = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            kid.to_string(),
            "<< /Type /Page /Parent 3 0 R >>".to_string(),
        ];
        open(&build(b"%PDF-1.7\n", 1, &objs, "").0)
    };
    assert_eq!(
        with_kid("<< /Parent 2 0 R /MediaBox [0 0 612 792] >>"),
        Ok(1)
    );
    assert_eq!(with_kid("<< /Type 7 /Parent 2 0 R >>"), Ok(1));
    assert_eq!(with_kid("<< /Type (Page) /Parent 2 0 R >>"), Ok(1));
    assert_eq!(with_kid("<< /Type /Page /Kids [4 0 R] >>"), Ok(1));
    assert_eq!(with_kid("<< /Parent 2 0 R /Kids null >>"), Ok(1));
    assert_eq!(
        with_kid("<< /Parent 2 0 R /Kids [4 0 R] /Count 1 >>"),
        Err(EngineError::Unsupported("nested page trees"))
    );
    assert_eq!(
        with_kid("<< /Parent 2 0 R /Kids 5 >>"),
        Err(EngineError::Unsupported("nested page trees"))
    );
    for wrong in [
        "<< /Type /Catalog >>",
        "<< /Type /Foo /Parent 2 0 R >>",
        "<< /Type /page >>",
    ] {
        assert_eq!(
            with_kid(wrong),
            Err(EngineError::Malformed {
                what: "page tree kid has no valid /Type",
                offset: None,
            }),
            "{wrong}"
        );
    }
}

/// #999 (#78 read such an entry as free until then): the only page's xref offset at or past the
/// end of the file, or one byte before it, holds no object, so the walk's resolve starts the
/// rebuild and the scan finds the page (qpdf 12.4.2, mutool 1.28.6 and pdfinfo 26.11.0 read its
/// 1 page too, crates/jpdf-engine/tests/rebuild.rs).
#[test]
fn xref_offset_past_end_of_file_starts_the_rebuild() {
    let good = minimal_pdf(1);
    let marker = b" 00000 n\r\n";
    let entry_at = good
        .windows(marker.len())
        .rposition(|w| w == marker)
        .unwrap()
        - 10;
    let pointing_at = |offset: usize| {
        let mut bad = good.clone();
        bad[entry_at..entry_at + 10].copy_from_slice(format!("{offset:010}").as_bytes());
        open_cause(&bad)
    };
    let len = good.len();
    for offset in [len, len + 1, 4_294_967_295, len - 1] {
        assert_eq!(
            pointing_at(offset),
            Ok((1, Some(RebuildCause::UsedEntry))),
            "{offset}"
        );
    }
}

/// #78: `startxref` at an integer that starts no cross-reference stream holds no section: it
/// was malformed (exit 2) until #1032 and now starts the rebuild (ADR 0021 point 2), never
/// unsupported (exit 3).
#[test]
fn startxref_at_a_non_xref_object_starts_the_rebuild() {
    let (pdf, xref_at) = build(b"%PDF-1.7\n", 1, &page_tree(1), "");
    let tail = format!("startxref\n{xref_at}\n");
    let at_catalog = String::from_utf8_lossy(&pdf).replace(&tail, "startxref\n9\n");
    assert_eq!(
        open_cause(at_catalog.as_bytes()),
        Ok((1, Some(RebuildCause::NoSectionAtOffset)))
    );
    // A cross-reference stream there is read as one since #575 (`/Size 2` asks for 2 records of
    // 4 bytes; the data is empty), and a filtered one is unsupported until its data is decoded.
    let mut stream = b"%PDF-1.7\n".to_vec();
    stream.extend(
        b"1 0 obj\n<< /Type /XRef /Size 2 /W [1 2 1] /Length 0 >>\nstream\n\nendstream\nendobj\n",
    );
    stream.extend(b"startxref\n9\n%%EOF\n");
    assert_eq!(
        open(&stream),
        Err(EngineError::Malformed {
            what: "cross-reference stream data too short",
            offset: Some(9),
        })
    );
    let filtered = String::from_utf8_lossy(&stream).replace("/Length 0", "/Filter /AHx /Length 0");
    assert_eq!(
        open(filtered.as_bytes()),
        Err(EngineError::Unsupported("filtered cross-reference streams"))
    );
}

/// #78, #575: a hybrid file (§7.5.8.4) reads its table first, then the `/XRefStm` stream, so the
/// stream can neither override a table entry nor fill a free one (qpdf and mutool read it so;
/// specs/core/xref.md, Hybrid files). Its type 2 entries lose to the table's here, so no
/// object stream is read.
#[test]
fn hybrid_file_is_read_through_its_table() {
    // Object 5 is a real cross-reference stream (§7.5.8), `/W [1 1 1]`, `/Index [3 2]`: object 3
    // free (type 0) and object 4 compressed in object stream 6 at index 0 (type 2). Object 6 is
    // that object stream (§7.5.7), holding `compressed` as object 4. `/XRefStm` points at object
    // 5 (its offset doesn't depend on the trailer).
    let hybrid = |compressed: &str| {
        let body = format!("4 0 {compressed}");
        let mut objs = page_tree(2);
        objs.push(
            b"<< /Type /XRef /Size 7 /Index [3 2] /W [1 1 1] /Length 6 >>\nstream\n\x00\x00\x00\x02\x06\x00\nendstream"
                .to_vec(),
        );
        objs.push(
            format!(
                "<< /Type /ObjStm /N 1 /First 4 /Length {} >>\nstream\n{body}\nendstream",
                body.len()
            )
            .into_bytes(),
        );
        let (probe, _) = build(b"%PDF-1.7\n", 1, &objs, "");
        let stream_at = probe.windows(8).position(|w| w == b"5 0 obj\n").unwrap();
        let extra = format!("/XRefStm {stream_at}");
        let (pdf, _) = build(b"%PDF-1.7\n", 1, &objs, &extra);
        assert_eq!(pdf.len(), probe.len() + extra.len());
        pdf
    };
    // The table lists both pages in use, and the stream would make object 3 free and object 4 an
    // intermediate node: a reader that let either stream entry override the table would lose
    // page 3 or report nested page trees.
    assert_eq!(open(&hybrid("<< /Type /Pages /Kids [] /Count 0 >>")), Ok(2));
    // Object 4's table record replaced by a complete free record (next free object 0,
    // generation 1), with a complete compressed page in the stream: a reader that filled free
    // table slots from the stream would count 2 pages. The kid is null instead.
    let pdf = hybrid("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << >> >>");
    let text = String::from_utf8_lossy(&pdf).into_owned();
    let entries: Vec<usize> = text.match_indices(" 00000 n\r\n").map(|(i, _)| i).collect();
    assert_eq!(entries.len(), 6);
    let record = entries[3] - 10;
    let mut only_in_stream = pdf.clone();
    only_in_stream[record..record + 18].copy_from_slice(b"0000000000 00001 f");
    assert_eq!(
        open(&only_in_stream),
        Err(EngineError::Malformed {
            what: "page tree kid is not a dictionary",
            offset: None,
        })
    );
}

/// `Malformed` with no offset, as the page-tree walk reports it.
fn malformed(what: &'static str) -> Result<usize, EngineError> {
    Err(EngineError::Malformed { what, offset: None })
}

/// Opens a file whose objects are `objs`, numbered from 1, `/Root 1 0 R`.
fn open_objects(objs: &[&str]) -> Result<usize, EngineError> {
    open(&build(b"%PDF-1.7\n", 1, objs, "").0)
}

const CATALOG: &str = "<< /Type /Catalog /Pages 2 0 R >>";
const PAGE: &str = "<< /Type /Page /Parent 2 0 R >>";

/// #555: the page tree root's `/Kids` may be an indirect array (ISO 32000-2 §7.3.10, §7.7.3.2
/// Table 30), resolved one hop; what it resolves to is checked like a direct `/Kids`.
#[test]
fn indirect_kids_array_is_resolved() {
    let with_kids = |kids: &str| {
        open_objects(&[
            CATALOG,
            "<< /Type /Pages /Kids 4 0 R /Count 1 >>",
            PAGE,
            kids,
        ])
    };
    assert_eq!(with_kids("[3 0 R]"), Ok(1));
    assert_eq!(with_kids("[]"), Ok(0));
    assert_eq!(
        with_kids("[3 0 R 3 0 R]"),
        malformed("page tree node appears twice")
    );
    assert_eq!(
        with_kids("[2 0 R]"),
        malformed("page tree node appears twice")
    );
    assert_eq!(
        with_kids("[3]"),
        malformed("page tree kid is not a reference")
    );
    // One hop: an object whose value is a reference to the array is not followed again.
    for not_array in ["5", "null", "<< /Kids [3 0 R] >>", "5 0 R"] {
        assert_eq!(
            open_objects(&[
                CATALOG,
                "<< /Type /Pages /Kids 4 0 R /Count 1 >>",
                PAGE,
                not_array,
                "[3 0 R]",
            ]),
            malformed("page tree /Kids is not an array"),
            "{not_array}"
        );
    }
    // A reference to a missing object is null (§7.3.10).
    assert_eq!(
        open_objects(&[CATALOG, "<< /Type /Pages /Kids 9 0 R /Count 1 >>", PAGE]),
        malformed("page tree /Kids is not an array")
    );
    // `max_pages` holds for the resolved array: at the limit it opens, one past it doesn't.
    let (pdf, _) = build(
        b"%PDF-1.7\n",
        1,
        &[
            CATALOG,
            "<< /Type /Pages /Kids 5 0 R /Count 2 >>",
            PAGE,
            PAGE,
            "[3 0 R 4 0 R]",
        ],
        "",
    );
    let with_max = |max_pages| {
        let limits = Limits {
            max_pages,
            ..Limits::default()
        };
        Document::open_slice(&pdf, &limits).map(|d| d.page_count())
    };
    assert_eq!(with_max(2), Ok(2));
    assert_eq!(with_max(1), Err(EngineError::LimitExceeded("pages")));
}

/// #555: a kid's `/Type` may be indirect, resolved one hop; its `/Kids` is resolved only when
/// the type is inferred from the shape (#78), and a reference to null is no entry (§7.3.7).
#[test]
fn indirect_kid_entries_are_resolved() {
    let with_kid = |kid: &str, obj4: &str| {
        open_objects(&[
            CATALOG,
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            kid,
            obj4,
            "/Pages",
            "<< /Type /Page /Parent 3 0 R >>",
        ])
    };
    let typed = "<< /Type 4 0 R /Parent 2 0 R >>";
    assert_eq!(with_kid(typed, "/Page"), Ok(1));
    assert_eq!(
        with_kid(typed, "/Pages"),
        Err(EngineError::Unsupported("nested page trees"))
    );
    assert_eq!(
        with_kid(typed, "/Foo"),
        malformed("page tree kid has no valid /Type")
    );
    // An indirect /Page wins over /Kids, as a direct one does.
    assert_eq!(with_kid("<< /Type 4 0 R /Kids [6 0 R] >>", "/Page"), Ok(1));
    // Not a name (a string, null, a reference, one hop only): inferred from the shape.
    for not_name in ["(Page)", "null", "5 0 R"] {
        assert_eq!(with_kid(typed, not_name), Ok(1), "{not_name}");
        assert_eq!(
            with_kid("<< /Type 4 0 R /Kids [6 0 R] >>", not_name),
            Err(EngineError::Unsupported("nested page trees")),
            "{not_name}"
        );
    }
    assert_eq!(with_kid("<< /Type 9 0 R /Parent 2 0 R >>", "null"), Ok(1));
    assert_eq!(
        with_kid("<< /Type 9 0 R /Kids [6 0 R] >>", "null"),
        Err(EngineError::Unsupported("nested page trees"))
    );
    // A typed kid's /Kids is never resolved (PR #734 R1.2): object 4 doesn't parse, and only
    // a walk that resolved it would fail.
    assert_eq!(with_kid("<< /Type /Page /Kids 4 0 R >>", "<<"), Ok(1));
    assert!(
        matches!(
            with_kid("<< /Parent 2 0 R /Kids 4 0 R >>", "<<"),
            Err(EngineError::Malformed { .. })
        ),
        "the untyped kid resolves its /Kids"
    );
    // An untyped kid's indirect /Kids: null (or missing) is a page, anything else a node.
    let kids4 = "<< /Parent 2 0 R /Kids 4 0 R >>";
    assert_eq!(with_kid(kids4, "null"), Ok(1));
    assert_eq!(with_kid("<< /Parent 2 0 R /Kids 9 0 R >>", "null"), Ok(1));
    assert_eq!(
        with_kid(kids4, "[6 0 R]"),
        Err(EngineError::Unsupported("nested page trees"))
    );
    assert_eq!(
        with_kid(kids4, "5"),
        Err(EngineError::Unsupported("nested page trees"))
    );
}

/// #555: the catalog is never a page tree node (§7.7.2). The `/Type` of the page tree root and
/// of the catalog is not read: qpdf, mutool and pdfinfo open the root and catalog variants
/// below, whatever `/Type` they have there (PR #734 R1.1).
#[test]
fn catalog_and_page_tree_root_are_checked() {
    // The issue's cases.
    assert_eq!(
        open_objects(&["<< /Type /Page /Pages 1 0 R /Kids [] >>"]),
        malformed("catalog is its own page tree root")
    );
    assert_eq!(
        open_objects(&["<< /Pages 1 0 R /Kids [2 0 R] >>", PAGE]),
        malformed("catalog is its own page tree root")
    );
    assert_eq!(
        open_objects(&["<< /Pages 2 0 R >>", "<< /Kids [1 0 R] >>"]),
        malformed("page tree kid is the catalog")
    );
    assert_eq!(
        open_objects(&[
            CATALOG,
            "<< /Type /Pages /Kids [3 0 R 1 0 R] /Count 2 >>",
            PAGE
        ]),
        malformed("page tree kid is the catalog")
    );
    // The root's /Type is not read (PR #734 R1.1): qpdf, mutool and pdfinfo count the kids
    // of a root with any /Type, so it is read as /Pages since it has /Kids.
    let with_root = |root: &str| open_objects(&[CATALOG, root, PAGE, "/Page"]);
    for root in [
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Foo /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Catalog /Kids [3 0 R] /Count 1 >>",
        "<< /Type (Page) /Kids [3 0 R] /Count 1 >>",
        "<< /Type 4 0 R /Kids [3 0 R] /Count 1 >>",
    ] {
        assert_eq!(with_root(root), Ok(1), "{root}");
    }
    // A catalog /Type is not checked (read leniently, as the reference engines do).
    for catalog in ["<< /Pages 2 0 R >>", "<< /Type /Foo /Pages 2 0 R >>"] {
        assert_eq!(
            open_objects(&[catalog, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", PAGE]),
            Ok(1),
            "{catalog}"
        );
    }
}

/// Audit 0007 AC.5's near misses, pinned: an untyped kid without `/Kids` is a page (#78), so an
/// empty dictionary or one with another `/Subtype` counts, as qpdf counts it.
#[test]
fn untyped_kid_without_kids_counts_as_a_page() {
    for kid in ["<< >>", "<< /Subtype /Link >>"] {
        assert_eq!(
            open_objects(&[CATALOG, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", kid]),
            Ok(1),
            "{kid}"
        );
    }
}

/// The xref entry of object 4 in [`open_entry4`]'s file.
#[derive(Debug, Clone, Copy)]
enum Entry4 {
    /// In use with generation 0, as `build` writes it.
    InUse,
    /// Free (`f`) with generation 1, the next generation of a deleted object (§7.5.4).
    Free,
}

/// Opens `objs` (numbered from 1, `/Root 1 0 R`) with object 4's xref entry set as `entry`.
/// `build`'s table is `xref`, the line `0 N`, then 20-byte entries from object 0 (§7.5.4), so
/// object 4's entry starts `4 × 20` bytes after that line. `None` when the entry is not where
/// that layout puts it (no `n` type byte there), so a layout change fails the test instead of
/// editing another byte. Returns the page count and the rebuild's cause; every entry point
/// (`each_open`) must agree on the count.
fn open_entry4(
    objs: &[&str],
    entry: Entry4,
) -> Option<Result<(usize, Option<RebuildCause>), EngineError>> {
    let (mut file, xref_at) = build(b"%PDF-1.7\n", 1, objs, "");
    let header = format!("xref\n0 {}\n", objs.len().saturating_add(1));
    let at = xref_at.checked_add(header.len())?.checked_add(4 * 20)?;
    let field = file.get_mut(at..at.checked_add(18)?)?;
    if field.last() != Some(&b'n') {
        return None;
    }
    if let Entry4::Free = entry {
        field.copy_from_slice(b"0000000000 00001 f");
    }
    let opened = open_cause(&file);
    let count = each_open(&file, &Limits::default()).map(|(n, _)| n);
    assert_eq!(count, opened.clone().map(|(n, _)| n), "each entry point");
    Some(opened)
}

/// #735 (PR #734 R1.5): a reference to a free entry or with another generation than its
/// entry's is null (§7.3.10), as a missing one is, for each indirect value the page tree walk
/// resolves (#555). Object 4 holds a value that changes the answer when it is read, so each
/// null case differs from its in-use `4 0 R` near miss. No case starts the rebuild
/// (specs/core/rebuild.md item 1): a free entry or another generation is null, not an in-use
/// entry that fails to hold its object.
#[test]
fn indirect_page_tree_references_to_free_or_other_generation_are_null() {
    let root = |kids: &str| format!("<< /Type /Pages /Kids {kids} /Count 1 >>");
    let flat = root("[3 0 R]");
    let nested = Err(EngineError::Unsupported("nested page trees"));
    // (object 2, object 3, object 4, the answer when object 4 is read, the null answer)
    let cases = [
        // The root's /Kids: null is not an array.
        (
            root("4 G R"),
            PAGE.to_string(),
            "[3 0 R]",
            Ok(1),
            malformed("page tree /Kids is not an array"),
        ),
        // A kid's /Type: /Foo is not a valid type; null leaves the kid untyped, so a page.
        (
            flat.clone(),
            "<< /Type 4 G R /Parent 2 0 R >>".to_string(),
            "/Foo",
            malformed("page tree kid has no valid /Type"),
            Ok(1),
        ),
        // A kid's /Type: /Pages makes the kid a node; null with /Kids [5 0 R] does too, so
        // the near miss is /Page, which a kid with /Kids reads as a leaf.
        (
            flat.clone(),
            "<< /Type 4 G R /Parent 2 0 R /Kids [5 0 R] >>".to_string(),
            "/Page",
            Ok(1),
            nested.clone(),
        ),
        // An untyped kid's /Kids: an array makes it a node; null is no entry, so a page.
        (
            flat.clone(),
            "<< /Parent 2 0 R /Kids 4 G R >>".to_string(),
            "[5 0 R]",
            nested,
            Ok(1),
        ),
    ];
    for (two, three, four, read, null) in &cases {
        let objs = |g: &str| {
            [
                CATALOG.to_string(),
                two.replace(" G ", &format!(" {g} ")),
                three.replace(" G ", &format!(" {g} ")),
                (*four).to_string(),
                "<< /Type /Page /Parent 3 0 R >>".to_string(),
            ]
        };
        let with = |g: &str, entry| {
            let objs = objs(g);
            let objs: Vec<&str> = objs.iter().map(String::as_str).collect();
            open_entry4(&objs, entry)
        };
        let case = format!("{two} {three} {four}");
        let no_rebuild = |r: &Result<usize, EngineError>| r.clone().map(|n| (n, None));
        let (read, null) = (no_rebuild(read), no_rebuild(null));
        assert_eq!(
            with("0", Entry4::InUse),
            Some(read.clone()),
            "in use: {case}"
        );
        assert_eq!(
            with("1", Entry4::InUse),
            Some(null.clone()),
            "generation 1: {case}"
        );
        assert_eq!(with("0", Entry4::Free), Some(null.clone()), "free: {case}");
        assert_eq!(
            with("1", Entry4::Free),
            Some(null.clone()),
            "free, generation 1: {case}"
        );
    }
}
