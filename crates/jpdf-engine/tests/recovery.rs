//! `Document::recovery()` on each tolerance's fixture and its near misses (ADR 0021 point 6,
//! Verification). Spec: specs/core/recovery.md, whose table names these fixtures. Every case
//! asserts the whole `Recovery` (no rebuild, exactly the listed kinds) and the page count.

use jpdf_engine::{Document, Limits, Recovery, Tolerance, Tolerances};

const CATALOG: &str = "<< /Type /Catalog /Pages 2 0 R >>";
const PAGES: &str = "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>";
const PAGE: &str = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>";

/// How a fixture departs from the intact file [`file`] writes by default.
struct Shape<'a> {
    objects: Vec<&'a str>,
    /// One xref entry for an object at the offset; the default is a 20-byte `n` record.
    entry: fn(usize) -> String,
    /// The trailer dictionary's entries; `None` writes `/Size <n> /Root 1 0 R`.
    trailer: Option<&'a str>,
    /// Bytes between the trailer and the `startxref` offset.
    to_offset: &'a str,
    /// Bytes after the `startxref` offset.
    tail: &'a str,
    /// Subtracted from the `startxref` offset.
    xref_back: usize,
    /// `(object index, value)`: an entry's offset moved back by `value` bytes, or, with
    /// `u64::MAX` bytes back, written as `9999999999` (past the end).
    moved: Vec<(usize, usize)>,
}

fn record(o: usize) -> String {
    format!("{o:010} 00000 n\r\n")
}

impl Default for Shape<'_> {
    fn default() -> Self {
        Self {
            objects: vec![CATALOG, PAGES, PAGE, PAGE],
            entry: record,
            trailer: None,
            to_offset: ">>\nstartxref\n",
            tail: "\n%%EOF\n",
            xref_back: 0,
            moved: Vec::new(),
        }
    }
}

const PAST_END: usize = usize::MAX;

/// Writes `shape`: a header, the objects numbered from 1, one xref section, its trailer.
fn file(shape: Shape<'_>) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (num, body) in (1..).zip(&shape.objects) {
        offsets.push(out.len());
        out.extend(format!("{num} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    for (i, back) in &shape.moved {
        if let Some(o) = offsets.get_mut(*i) {
            *o = if *back == PAST_END {
                9_999_999_999
            } else {
                o.saturating_sub(*back)
            };
        }
    }
    let xref_at = out.len();
    let n = shape.objects.len().saturating_add(1);
    out.extend(format!("xref\n0 {n}\n0000000000 65535 f\r\n").as_bytes());
    for o in offsets {
        out.extend((shape.entry)(o).as_bytes());
    }
    let default_trailer = format!("/Size {n} /Root 1 0 R");
    let trailer = shape.trailer.unwrap_or(&default_trailer);
    out.extend(format!("trailer\n<< {trailer} {}", shape.to_offset).as_bytes());
    out.extend(format!("{}{}", xref_at.saturating_sub(shape.xref_back), shape.tail).as_bytes());
    out
}

/// `base` with an update that writes object 4 again (the same page), with `trailer` and
/// `/Prev` to `base`'s section (ISO 32000-2 §7.5.6).
fn update(base: Vec<u8>, trailer: &str) -> Option<Vec<u8>> {
    let at = base.windows(9).rposition(|w| w == b"startxref")?;
    let prev: usize = String::from_utf8_lossy(base.get(at.saturating_add(9)..)?)
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let mut out = base;
    let obj = out.len();
    out.extend(format!("4 0 obj\n{PAGE}\nendobj\n").as_bytes());
    let xref_at = out.len();
    out.extend(
        format!(
            "xref\n4 1\n{}trailer\n<< {trailer} /Prev {prev} >>\nstartxref\n{xref_at}\n%%EOF\n",
            record(obj)
        )
        .as_bytes(),
    );
    Some(out)
}

fn with(objects: Vec<&str>) -> Shape<'_> {
    Shape {
        objects,
        ..Shape::default()
    }
}

fn trailer(t: &str) -> Shape<'_> {
    Shape {
        trailer: Some(t),
        ..Shape::default()
    }
}

/// `data` with its last xref entry ended by a bare LF: only the end-of-line check of the
/// record layout sees it (no entry follows it).
fn last_entry_bare_lf(data: Vec<u8>) -> Option<Vec<u8>> {
    let at = data.windows(10).position(|w| w == b"n\r\ntrailer")?;
    Some(
        [
            data.get(..=at)?,
            b"\ntrailer",
            data.get(at.checked_add(10)?..)?,
        ]
        .concat(),
    )
}

/// A fixture: its name (as in specs/core/recovery.md), the file, the kinds it sets.
type Case = (&'static str, Vec<u8>, Vec<Tolerance>);

/// The fixture cases.
fn cases() -> Option<Vec<Case>> {
    use Tolerance::*;
    let page_count = |pages: &'static str| with(vec![CATALOG, pages, PAGE, PAGE, "2"]);
    let catalog = |body: &'static str| with(vec![body, PAGES, PAGE, PAGE, "/Catalog"]);
    let root = |body: &'static str| with(vec![CATALOG, body, PAGE, PAGE, "/Pages"]);
    Some(vec![
        ("intact", file(Shape::default()), vec![]),
        // startxref layout (§7.5.5)
        (
            "startxref-crlf",
            file(Shape {
                tail: "\r\n%%EOF\r\n",
                ..Shape::default()
            }),
            vec![],
        ),
        (
            "startxref-no-final-eol",
            file(Shape {
                tail: "\n%%EOF",
                ..Shape::default()
            }),
            vec![],
        ),
        (
            "startxref-junk-after",
            file(Shape {
                tail: "\n%%EOF\njunk\n",
                ..Shape::default()
            }),
            vec![StartxrefLayout],
        ),
        (
            "startxref-blank-lines",
            file(Shape {
                tail: "\n%%EOF\n\n",
                ..Shape::default()
            }),
            vec![StartxrefLayout],
        ),
        (
            "startxref-no-eof",
            file(Shape {
                tail: "\n",
                ..Shape::default()
            }),
            vec![StartxrefLayout],
        ),
        (
            "startxref-one-line",
            file(Shape {
                to_offset: ">>\nstartxref ",
                ..Shape::default()
            }),
            vec![StartxrefLayout],
        ),
        (
            "startxref-mid-line",
            file(Shape {
                to_offset: ">> startxref\n",
                ..Shape::default()
            }),
            vec![StartxrefLayout],
        ),
        // xref entry layout (§7.5.4)
        (
            "entry-sp-lf",
            file(Shape {
                entry: |o| format!("{o:010} 00000 n \n"),
                ..Shape::default()
            }),
            vec![],
        ),
        (
            "entry-sp-cr",
            file(Shape {
                entry: |o| format!("{o:010} 00000 n \r"),
                ..Shape::default()
            }),
            vec![],
        ),
        (
            "entry-bare-lf",
            file(Shape {
                entry: |o| format!("{o:010} 00000 n\n"),
                ..Shape::default()
            }),
            vec![XrefEntryLayout],
        ),
        (
            "entry-bare-cr",
            file(Shape {
                entry: |o| format!("{o:010} 00000 n\r"),
                ..Shape::default()
            }),
            vec![XrefEntryLayout],
        ),
        (
            "entry-last-bare-lf",
            last_entry_bare_lf(file(Shape::default()))?,
            vec![XrefEntryLayout],
        ),
        (
            "entry-padded-field",
            file(Shape {
                entry: |o| format!("{o:09}  00000 n\r\n"),
                ..Shape::default()
            }),
            vec![XrefEntryLayout],
        ),
        (
            "entry-blank-line",
            file(Shape {
                entry: |o| format!("{o:010} 00000 n\r\n\n"),
                ..Shape::default()
            }),
            vec![XrefEntryLayout],
        ),
        // offsets before their token (§7.5.4, §7.5.5)
        (
            "object-offset-at-eol",
            file(Shape {
                moved: vec![(2, 1)],
                ..Shape::default()
            }),
            vec![OffsetBeforeToken],
        ),
        (
            "startxref-offset-at-eol",
            file(Shape {
                xref_back: 1,
                ..Shape::default()
            }),
            vec![OffsetBeforeToken],
        ),
        // in-use offsets past the end (#78)
        (
            "past-end-unused",
            file(Shape {
                objects: vec![CATALOG, PAGES, PAGE, PAGE, "<< >>"],
                moved: vec![(4, PAST_END)],
                ..Shape::default()
            }),
            vec![OffsetPastEnd],
        ),
        (
            "past-end-replaced",
            update(
                file(Shape {
                    moved: vec![(3, PAST_END)],
                    ..Shape::default()
                }),
                "/Size 5 /Root 1 0 R",
            )?,
            vec![],
        ),
        // trailer entries (§7.5.5, §7.5.6)
        (
            "update-with-root",
            update(file(Shape::default()), "/Size 5 /Root 1 0 R")?,
            vec![],
        ),
        (
            "update-no-root",
            update(file(Shape::default()), "/Size 5")?,
            vec![TrailerEntryFallback],
        ),
        (
            "update-root-integer",
            update(file(Shape::default()), "/Size 5 /Root 7")?,
            vec![TrailerEntryFallback],
        ),
        (
            "update-no-size",
            update(file(Shape::default()), "/Root 1 0 R")?,
            vec![TrailerEntryFallback],
        ),
        // A repeated /Root is read by its last entry (P22, #976): a usable last entry is the
        // newest trailer's own, and an unusable one is none, so the older trailer gives it.
        // (Before #976, `duplicate-root-usable-first`, `/Root 1 0 R /Root 7`, kept the first
        // usable entry and `duplicate-root-unusable-first`, `/Root 7 /Root 1 0 R`, set this
        // kind.)
        (
            "duplicate-root-usable-last",
            file(trailer("/Size 5 /Root 7 /Root 1 0 R")),
            vec![],
        ),
        (
            "update-duplicate-root-unusable-last",
            update(file(Shape::default()), "/Size 5 /Root 1 0 R /Root 7")?,
            vec![TrailerEntryFallback],
        ),
        ("no-size", file(trailer("/Root 1 0 R")), vec![SizeMissing]),
        (
            "size-not-integer",
            file(trailer("/Size (5) /Root 1 0 R")),
            vec![SizeMissing],
        ),
        ("size-above", file(trailer("/Size 9 /Root 1 0 R")), vec![]),
        (
            "size-top-entry",
            file(trailer("/Size 4 /Root 1 0 R")),
            vec![SizeTooSmall],
        ),
        (
            "size-below",
            file(trailer("/Size 3 /Root 1 0 R")),
            vec![SizeTooSmall],
        ),
        (
            "encrypt-null-alone",
            update(file(Shape::default()), "/Size 5 /Root 1 0 R /Encrypt null")?,
            vec![],
        ),
        (
            "encrypt-null-over-older",
            update(
                file(trailer("/Size 5 /Root 1 0 R /Encrypt 9 0 R")),
                "/Size 5 /Root 1 0 R /Encrypt null",
            )?,
            vec![EncryptNullOverOlder],
        ),
        (
            "encrypt-absent-over-older",
            update(
                file(trailer("/Size 5 /Root 1 0 R /Encrypt 9 0 R")),
                "/Size 5 /Root 1 0 R",
            )?,
            vec![EncryptAbsentOverOlder],
        ),
        (
            "encrypt-absent-over-older-null",
            update(
                file(trailer("/Size 5 /Root 1 0 R /Encrypt null")),
                "/Size 5 /Root 1 0 R",
            )?,
            vec![],
        ),
        (
            "xrefstm",
            file(trailer("/Size 5 /Root 1 0 R /XRefStm 3")),
            vec![XRefStmIgnored],
        ),
        (
            "xrefstm-null",
            file(trailer("/Size 5 /Root 1 0 R /XRefStm null")),
            vec![],
        ),
        // A repeated /XRefStm is read by its last entry (P22, #976): a value last is tried, a
        // null last is no entry.
        (
            "xrefstm-repeat-value-last",
            file(trailer("/Size 5 /Root 1 0 R /XRefStm null /XRefStm 3")),
            vec![XRefStmIgnored],
        ),
        (
            "xrefstm-repeat-null-last",
            file(trailer("/Size 5 /Root 1 0 R /XRefStm 3 /XRefStm null")),
            vec![],
        ),
        // names (§7.3.5)
        (
            "name-escape",
            file(with(vec![
                "<< /Type /Catalog /Pages 2 0 R /X#23 1 >>",
                PAGES,
                PAGE,
                PAGE,
            ])),
            vec![],
        ),
        (
            "name-stray-hash",
            file(with(vec![
                "<< /Type /Catalog /Pages 2 0 R /X# 1 >>",
                PAGES,
                PAGE,
                PAGE,
            ])),
            vec![NameEscape],
        ),
        (
            "name-one-hex-digit",
            file(with(vec![
                "<< /Type /Catalog /Pages 2 0 R /X#4 1 >>",
                PAGES,
                PAGE,
                PAGE,
            ])),
            vec![NameEscape],
        ),
        (
            "name-hash-non-hex",
            file(with(vec![
                "<< /Type /Catalog /Pages 2 0 R /X#zz 1 >>",
                PAGES,
                PAGE,
                PAGE,
            ])),
            vec![NameEscape],
        ),
        (
            "name-hash-00",
            file(with(vec![
                "<< /Type /Catalog /Pages 2 0 R /X#00Y 1 >>",
                PAGES,
                PAGE,
                PAGE,
            ])),
            vec![NameEscape],
        ),
        (
            "name-hash-01",
            file(with(vec![
                "<< /Type /Catalog /Pages 2 0 R /X#01Y 1 >>",
                PAGES,
                PAGE,
                PAGE,
            ])),
            vec![],
        ),
        (
            "name-in-trailer",
            file(trailer("/Size 5 /Root 1 0 R /X# 1")),
            vec![NameEscape],
        ),
        // the catalog and the page tree (§7.7.2, §7.7.3)
        (
            "catalog-type-indirect",
            file(catalog("<< /Type 5 0 R /Pages 2 0 R >>")),
            vec![],
        ),
        (
            "catalog-untyped",
            file(catalog("<< /Pages 2 0 R >>")),
            vec![CatalogType],
        ),
        (
            "catalog-typed-foo",
            file(catalog("<< /Type /Foo /Pages 2 0 R >>")),
            vec![CatalogType],
        ),
        (
            "root-type-indirect",
            file(root("<< /Type 5 0 R /Kids [3 0 R 4 0 R] /Count 2 >>")),
            vec![],
        ),
        (
            "root-untyped",
            file(root("<< /Kids [3 0 R 4 0 R] /Count 2 >>")),
            vec![PageTreeRootType],
        ),
        (
            "root-typed-page",
            file(root("<< /Type /Page /Kids [3 0 R 4 0 R] /Count 2 >>")),
            vec![PageTreeRootType],
        ),
        (
            "kid-untyped",
            file(with(vec![
                CATALOG,
                PAGES,
                PAGE,
                "<< /Parent 2 0 R /MediaBox [0 0 612 792] >>",
            ])),
            vec![UntypedPage],
        ),
        (
            "kid-type-null",
            file(with(vec![
                CATALOG,
                PAGES,
                PAGE,
                "<< /Type null /Parent 2 0 R >>",
            ])),
            vec![UntypedPage],
        ),
        (
            "count-indirect",
            file(page_count(
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 5 0 R >>",
            )),
            vec![],
        ),
        (
            "count-indirect-free",
            file(page_count(
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 9 0 R >>",
            )),
            vec![PageCountMismatch],
        ),
        (
            "count-wrong",
            file(page_count(
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 5 >>",
            )),
            vec![PageCountMismatch],
        ),
        (
            "count-missing",
            file(page_count("<< /Type /Pages /Kids [3 0 R 4 0 R] >>")),
            vec![PageCountMismatch],
        ),
        (
            "count-real",
            file(page_count(
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2.0 >>",
            )),
            vec![PageCountMismatch],
        ),
        // two kinds in one file
        (
            "two-kinds",
            file(Shape {
                objects: vec!["<< /Pages 2 0 R >>", PAGES, PAGE, PAGE],
                tail: "\n%%EOF\njunk\n",
                ..Shape::default()
            }),
            vec![StartxrefLayout, CatalogType],
        ),
    ])
}

#[test]
fn each_tolerance_sets_exactly_its_kind() {
    for (name, data, kinds) in cases().expect("fixtures") {
        let doc =
            Document::open(&data, &Limits::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(doc.page_count(), 2, "{name}");
        assert_eq!(
            doc.recovery(),
            Recovery::with_tolerances(Tolerances::of(&kinds)),
            "{name}"
        );
        assert_eq!(doc.recovery().rebuild(), None, "{name}");
        assert_eq!(doc.recovery().is_intact(), kinds.is_empty(), "{name}");
    }
}

/// `data` with object 5's header naming object 6, so its entry doesn't hold it.
fn break_object_5(mut data: Vec<u8>) -> Option<Vec<u8>> {
    let at = data.windows(7).position(|w| w == b"5 0 obj")?;
    *data.get_mut(at)? = b'6';
    Some(data)
}

/// Item 4 of specs/core/recovery.md: the catalog's `/Type` and the root's `/Type` and `/Count`
/// are read after the kids, so a malformed tree fails with the walk's own error; a reference
/// among them that doesn't hold its object (object 5 here) never fails the open: it reads as
/// a value that is not the expected one, and sets the kind.
#[test]
fn the_report_reads_never_fail_the_open() {
    let catalog_ref = "<< /Type 5 0 R /Pages 2 0 R >>";
    let root_ref = "<< /Type 5 0 R /Kids [3 0 R 4 0 R] /Count 2 >>";
    let count_ref = "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 5 0 R >>";
    for (catalog, root) in [
        (catalog_ref, PAGES),
        (CATALOG, root_ref),
        (CATALOG, count_ref),
    ] {
        let data = break_object_5(file(with(vec![catalog, root, PAGE, "7", "/Catalog"])));
        let err = Document::open(&data.expect("fixture"), &Limits::default()).map(|_| ());
        assert!(
            matches!(err, Err(jpdf_engine::EngineError::Malformed { what, .. })
                if what == "page tree kid is not a dictionary"),
            "{catalog} {root}: {err:?}"
        );
    }
    use Tolerance::*;
    for (catalog, root, kind) in [
        (catalog_ref, PAGES, CatalogType),
        (CATALOG, root_ref, PageTreeRootType),
        (CATALOG, count_ref, PageCountMismatch),
    ] {
        let data = break_object_5(file(with(vec![catalog, root, PAGE, PAGE, "/Catalog"])));
        let doc = Document::open(&data.expect("fixture"), &Limits::default())
            .unwrap_or_else(|e| panic!("{catalog} {root}: {e}"));
        assert_eq!(doc.page_count(), 2);
        assert_eq!(
            doc.recovery(),
            Recovery::with_tolerances(Tolerances::of(&[kind])),
            "{catalog} {root}"
        );
    }
}

/// Item 4: a limit met by a report read fails the open, never sets the kind. The catalog's
/// `/Type` (object 5, `/Catalog`) is the last object the open builds, so the smallest
/// `max_objects_per_document` that opens the file, minus one, stops at that resolve.
#[test]
fn a_limit_in_a_report_read_fails_the_open() {
    let data = file(with(vec![
        "<< /Type 5 0 R /Pages 2 0 R >>",
        PAGES,
        PAGE,
        PAGE,
        "/Catalog",
    ]));
    let open = |n: usize| {
        let limits = Limits {
            max_objects_per_document: n,
            ..Limits::default()
        };
        Document::open(&data, &limits).map(|d| d.recovery())
    };
    let n = (1..1000).find(|n| open(*n).is_ok()).expect("opens");
    assert_eq!(open(n), Ok(Recovery::with_tolerances(Tolerances::NONE)));
    assert_eq!(
        open(n - 1),
        Err(jpdf_engine::EngineError::LimitExceeded(
            "objects per document"
        ))
    );
    // Without the indirect `/Type`, the same limit opens the file: the failure is the report
    // read's.
    let direct = file(with(vec![CATALOG, PAGES, PAGE, PAGE, "/Catalog"]));
    let limits = Limits {
        max_objects_per_document: n - 1,
        ..Limits::default()
    };
    assert!(Document::open(&direct, &limits).is_ok());
}

/// Every kind the open can set has a fixture that sets it, so a kind no reader sets fails
/// here. jpdf-crypt's kind is not on the open's path until #581 wires the handler in; its own
/// test (`permissions_are_the_low_32_bits`) sets it.
#[test]
fn every_kind_has_a_fixture() {
    let set = cases()
        .expect("fixtures")
        .iter()
        .fold(Tolerances::NONE, |all, (_, _, kinds)| {
            all.union(Tolerances::of(kinds))
        });
    let open_kinds: Vec<_> = Tolerance::ALL
        .into_iter()
        .filter(|k| *k != Tolerance::PermissionsOutOfRange)
        .collect();
    assert_eq!(set.iter().collect::<Vec<_>>(), open_kinds);
}
