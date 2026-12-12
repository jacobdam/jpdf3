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
    update_objects(base, 4, &[PAGE], trailer)
}

/// `base` with an update that writes `bodies` as objects `first`, `first + 1`, ..., in one
/// subsection, with `trailer` and `/Prev` to `base`'s section. A `trailer` that holds `PREV`
/// gets the offset there instead, and no `/Prev` after it.
fn update_objects(base: Vec<u8>, first: usize, bodies: &[&str], trailer: &str) -> Option<Vec<u8>> {
    let at = base.windows(9).rposition(|w| w == b"startxref")?;
    let prev: usize = String::from_utf8_lossy(base.get(at.saturating_add(9)..)?)
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let trailer = if trailer.contains("PREV") {
        trailer.replace("PREV", &prev.to_string())
    } else {
        format!("{trailer} /Prev {prev}")
    };
    let mut out = base;
    let mut records = String::new();
    for (num, body) in (first..).zip(bodies) {
        records.push_str(&record(out.len()));
        out.extend(format!("{num} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let xref_at = out.len();
    let n = bodies.len();
    out.extend(
        format!(
            "xref\n{first} {n}\n{records}trailer\n<< {trailer} >>\nstartxref\n{xref_at}\n%%EOF\n"
        )
        .as_bytes(),
    );
    Some(out)
}

/// A file read through a cross-reference stream (ISO 32000-2 §7.5.8): the catalog and the root
/// as objects 1 and 2, both pages (3 and 4) in the object stream 5 (§7.5.7), and the
/// cross-reference stream 6, whose dictionary is `/Type /XRef /Size 7 /W [1 4 2] /Root 1 0 R
/// /Length 49` then `xref`. `objstm` follows the object stream's own `/Type /ObjStm /N 2
/// /First f /Length l`. With `hybrid`, a table section with only object 0 follows, whose
/// trailer is `hybrid` with `XREFSTM` replaced by the stream's offset, and `startxref` names
/// the table (§7.5.8.4).
fn stream_file(objstm: &str, xref: &str, hybrid: Option<&str>) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let catalog = out.len();
    out.extend(format!("1 0 obj\n{CATALOG}\nendobj\n").as_bytes());
    let pages = out.len();
    out.extend(format!("2 0 obj\n{PAGES}\nendobj\n").as_bytes());
    let head = objstm_head();
    let content = format!("{head}{PAGE} {PAGE}");
    let objstm_at = out.len();
    out.extend(
        format!(
            "5 0 obj\n<< /Type /ObjStm /N 2 /First {} /Length {} {objstm} >>\nstream\n\
             {content}\nendstream\nendobj\n",
            head.len(),
            content.len()
        )
        .as_bytes(),
    );
    let at = out.len();
    let one = |kind: u8, field: usize, gen_or_index: u16| {
        let mut r = vec![kind];
        r.extend(u32::try_from(field).unwrap_or(u32::MAX).to_be_bytes());
        r.extend(gen_or_index.to_be_bytes());
        r
    };
    let records = [
        one(0, 0, 65535),
        one(1, catalog, 0),
        one(1, pages, 0),
        one(2, 5, 0),
        one(2, 5, 1),
        one(1, objstm_at, 0),
        one(1, at, 0),
    ]
    .concat();
    out.extend(
        format!(
            "6 0 obj\n<< /Type /XRef /Size 7 /W [1 4 2] /Root 1 0 R /Length {} {xref} >>\n\
             stream\n",
            records.len()
        )
        .as_bytes(),
    );
    out.extend(records);
    out.extend(b"\nendstream\nendobj\n");
    let start = match hybrid {
        None => at,
        Some(t) => {
            let table = out.len();
            let t = t.replace("XREFSTM", &at.to_string());
            out.extend(format!("xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< {t} >>\n").as_bytes());
            table
        }
    };
    out.extend(format!("startxref\n{start}\n%%EOF\n").as_bytes());
    out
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

/// The object stream's `/First` and `/Length` again, after [`stream_file`]'s own (the same
/// values).
static OBJSTM_FIRST: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| format!("/First {}", objstm_head().len()));
static OBJSTM_LENGTH: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!(
        "/Length {}",
        format!("{}{PAGE} {PAGE}", objstm_head()).len()
    )
});

/// The pairs [`stream_file`]'s object stream starts with.
fn objstm_head() -> String {
    format!("3 0 4 {} ", PAGE.len().saturating_add(1))
}

/// `data` with the `nth` (from 0) occurrence of `from` replaced by `to`, of the same length, so
/// no offset moves: in [`stream_file`], occurrence 0 of a stream's bytes is the object stream's
/// and 1 the cross-reference stream's.
fn swap(data: Vec<u8>, from: &str, to: &str, nth: usize) -> Option<Vec<u8>> {
    if from.len() != to.len() {
        return None;
    }
    let at = data
        .windows(from.len())
        .enumerate()
        .filter(|(_, w)| *w == from.as_bytes())
        .nth(nth)?
        .0;
    Some(
        [
            data.get(..at)?,
            to.as_bytes(),
            data.get(at.checked_add(from.len())?..)?,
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
        // In-use offsets past the end: no tolerance since #999. An entry nothing resolves
        // changes nothing (ADR 0021 row 4); one the open resolves starts the rebuild
        // (crates/jpdf-engine/tests/rebuild.rs).
        (
            "past-end-unused",
            file(Shape {
                objects: vec![CATALOG, PAGES, PAGE, PAGE, "<< >>"],
                moved: vec![(4, PAST_END)],
                ..Shape::default()
            }),
            vec![],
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
        // `update-no-root` and `update-root-integer` are refused since ADR 0039 point 3
        // (`root_comes_from_the_newest_trailer_only`).
        (
            "update-no-size",
            update(file(Shape::default()), "/Root 1 0 R")?,
            vec![TrailerEntryFallback],
        ),
        // A repeated /Root is read by its last entry (P22, #976) and reported (#1120): a usable
        // last entry is the newest trailer's own; an unusable one is no `/Root`, refused
        // (`root_comes_from_the_newest_trailer_only`). (Before #976, `/Root 1 0 R /Root 7`,
        // `duplicate-root-usable-first`, kept the first usable entry, and `/Root 7 /Root 1 0 R`,
        // `duplicate-root-unusable-first`, also set `TrailerEntryFallback`.)
        (
            "duplicate-root-usable-last",
            file(trailer("/Size 5 /Root 7 /Root 1 0 R")),
            vec![RepeatedKey],
        ),
        // `/Prev 0` where offset 0 holds the header: no `/Prev` (ADR 0021 row 6, #1141). Its
        // near misses, a section at offset 0, are in rebuild.rs (`prev_zero_at_a_section_is_followed`).
        (
            "prev-zero",
            file(trailer("/Size 5 /Root 1 0 R /Prev 0")),
            vec![PrevZero],
        ),
        (
            "prev-zero-stream",
            stream_file("", "/Prev 0", None),
            vec![PrevZero],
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
            vec![XRefStmIgnored, RepeatedKey],
        ),
        (
            "xrefstm-repeat-null-last",
            file(trailer("/Size 5 /Root 1 0 R /XRefStm 3 /XRefStm null")),
            vec![RepeatedKey],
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
        // ADR 0039's neighbors of `count-wrong`, each kept by its Decision point 3.
        (
            "count-zero",
            file(page_count(
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 0 >>",
            )),
            vec![PageCountMismatch],
        ),
        (
            "count-negative",
            file(page_count(
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count -1 >>",
            )),
            vec![PageCountMismatch],
        ),
        (
            "count-wrong-low",
            file(page_count(
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 1 >>",
            )),
            vec![PageCountMismatch],
        ),
        (
            "count-wrong-3",
            file(page_count(
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 3 >>",
            )),
            vec![PageCountMismatch],
        ),
        (
            "count-real",
            file(page_count(
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2.0 >>",
            )),
            vec![PageCountMismatch],
        ),
        // a repeated key the open reads (#1120): each reading site, then near misses
        (
            "repeat-trailer-size",
            file(trailer("/Size 5 /Size 5 /Root 1 0 R")),
            vec![RepeatedKey],
        ),
        (
            "repeat-update-root",
            update(file(Shape::default()), "/Size 5 /Root 1 0 R /Root 1 0 R")?,
            vec![RepeatedKey],
        ),
        (
            "repeat-update-prev",
            update(
                file(Shape::default()),
                "/Size 5 /Root 1 0 R /Prev PREV /Prev PREV",
            )?,
            vec![RepeatedKey],
        ),
        (
            "repeat-older-root-size-unread",
            update(
                file(trailer("/Size 5 /Size 5 /Root 1 0 R /Root 1 0 R")),
                "/Size 5 /Root 1 0 R",
            )?,
            vec![],
        ),
        (
            "repeat-older-size-read",
            update(file(trailer("/Size 5 /Size 5 /Root 1 0 R")), "/Root 1 0 R")?,
            vec![TrailerEntryFallback, RepeatedKey],
        ),
        (
            "repeat-older-encrypt",
            update(
                file(trailer("/Size 5 /Root 1 0 R /Encrypt 9 0 R /Encrypt 9 0 R")),
                "/Size 5 /Root 1 0 R",
            )?,
            vec![EncryptAbsentOverOlder, RepeatedKey],
        ),
        (
            "repeat-unread-keys",
            file(Shape {
                objects: vec![
                    "<< /Type /Catalog /Pages 2 0 R /Lang (a) /Lang (b) >>",
                    "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /X 1 /X 1 >>",
                    PAGE,
                    "<< /Type /Page /Parent 2 0 R /Parent 2 0 R /MediaBox [0 0 1 1] >>",
                ],
                trailer: Some("/Size 5 /Root 1 0 R /Info 1 0 R /Info 1 0 R"),
                ..Shape::default()
            }),
            vec![],
        ),
        ("stream-intact", stream_file("", "", None), vec![]),
        // The stream readings (#980; specs/core/streams.md items 4, 5 and 7), on the object
        // stream (0) and the cross-reference stream (1).
        (
            "stream-start-cr",
            swap(stream_file("", "", None), ">>\nstream\n", ">>\nstream\r", 0)?,
            vec![StreamDataStart],
        ),
        (
            "stream-start-space-lf",
            swap(stream_file("", "", None), ">>\nstream\n", ">>stream \n", 0)?,
            vec![StreamDataStart],
        ),
        (
            "stream-start-xref-cr",
            swap(stream_file("", "", None), ">>\nstream\n", ">>\nstream\r", 1)?,
            vec![StreamDataStart],
        ),
        (
            "stream-start-crlf",
            swap(stream_file("", "", None), ">>\nstream\n", ">>stream\r\n", 0)?,
            vec![],
        ),
        (
            "stream-endstream-glued",
            swap(
                stream_file("", "", None),
                "endstream\nendobj",
                "endstreamxendobj",
                0,
            )?,
            vec![EndstreamGlued],
        ),
        (
            "stream-endstream-glued-xref",
            swap(
                stream_file("", "", None),
                "endstream\nendobj",
                "endstreamendobj\n",
                1,
            )?,
            vec![EndstreamGlued],
        ),
        (
            "stream-endstream-delimiter",
            swap(
                stream_file("", "", None),
                "endstream\nendobj",
                "endstream%endobj",
                0,
            )?,
            vec![],
        ),
        (
            "stream-length-missing",
            swap(
                stream_file("", "", None),
                &OBJSTM_LENGTH,
                &" ".repeat(OBJSTM_LENGTH.len()),
                0,
            )?,
            vec![StreamLengthRecovered],
        ),
        (
            "stream-length-long-xref",
            swap(stream_file("", "", None), "/Length 49", "/Length 59", 0)?,
            vec![StreamLengthRecovered],
        ),
        // #1025: a `/Length` one byte over the records takes the LF before `endstream` into
        // the data, which the records don't read; in a hybrid file's `/XRefStm` too.
        (
            "xref-stream-data-long",
            swap(stream_file("", "", None), "/Length 49", "/Length 50", 0)?,
            vec![XrefStreamDataLong],
        ),
        (
            "xrefstm-data-long",
            swap(
                stream_file("", "", Some("/Size 7 /Root 1 0 R /XRefStm XREFSTM")),
                "/Length 49",
                "/Length 50",
                0,
            )?,
            vec![XrefStreamDataLong],
        ),
        (
            "repeat-xref-type",
            stream_file("", "/Type /XRef", None),
            vec![RepeatedKey],
        ),
        (
            "repeat-xref-size",
            stream_file("", "/Size 7", None),
            vec![RepeatedKey],
        ),
        (
            "repeat-xref-w",
            stream_file("", "/W [1 4 2]", None),
            vec![RepeatedKey],
        ),
        (
            "repeat-xref-index",
            stream_file("", "/Index [0 7] /Index [0 7]", None),
            vec![RepeatedKey],
        ),
        (
            "repeat-xref-index-once",
            stream_file("", "/Index [0 7]", None),
            vec![],
        ),
        (
            "repeat-xref-filter",
            stream_file("", "/Filter [] /Filter []", None),
            vec![RepeatedKey],
        ),
        (
            "repeat-xref-length",
            stream_file("", "/Length 49", None),
            vec![RepeatedKey],
        ),
        (
            "repeat-xref-unread",
            stream_file("", "/X 1 /X 1", None),
            vec![],
        ),
        (
            "repeat-objstm-type",
            stream_file("/Type /ObjStm", "", None),
            vec![RepeatedKey],
        ),
        (
            "repeat-objstm-type-last",
            stream_file("/Type /XRef", "", None),
            vec![RepeatedKey, ObjStmType],
        ),
        (
            "repeat-objstm-type-null-last",
            stream_file("/Type null", "", None),
            vec![RepeatedKey, ObjStmType],
        ),
        // The last entry is `/ObjStm`: a wrong first entry notes no `ObjStmType` (P22).
        (
            "repeat-objstm-type-first",
            swap(
                stream_file("/Type /ObjStm", "", None),
                "/Type /ObjStm",
                "/Type /XRef  ",
                0,
            )?,
            vec![RepeatedKey],
        ),
        // An object stream's `/Type` other than `/ObjStm` (#1038; specs/core/xref.md, Object
        // streams item 2), keeping every offset: no key, then another name.
        (
            "objstm-type-missing",
            swap(
                stream_file("", "", None),
                "/Type /ObjStm",
                "/Xype /ObjStm",
                0,
            )?,
            vec![ObjStmType],
        ),
        (
            "objstm-type-xref",
            swap(
                stream_file("", "", None),
                "/Type /ObjStm",
                "/Type /XRef  ",
                0,
            )?,
            vec![ObjStmType],
        ),
        (
            "repeat-objstm-n",
            stream_file("/N 2", "", None),
            vec![RepeatedKey],
        ),
        (
            "repeat-objstm-first",
            stream_file(&OBJSTM_FIRST, "", None),
            vec![RepeatedKey],
        ),
        (
            "repeat-objstm-filter",
            stream_file("/Filter [] /Filter []", "", None),
            vec![RepeatedKey],
        ),
        (
            "repeat-objstm-length",
            stream_file(&OBJSTM_LENGTH, "", None),
            vec![RepeatedKey],
        ),
        (
            "repeat-objstm-unread",
            stream_file("/X 1 /X 1", "", None),
            vec![],
        ),
        (
            "hybrid-intact",
            stream_file("", "", Some("/Size 7 /Root 1 0 R /XRefStm XREFSTM")),
            vec![],
        ),
        (
            "repeat-xrefstm",
            stream_file(
                "",
                "",
                Some("/Size 7 /Root 1 0 R /XRefStm XREFSTM /XRefStm XREFSTM"),
            ),
            vec![RepeatedKey],
        ),
        (
            "repeat-catalog-pages",
            file(catalog("<< /Type /Catalog /Pages 2 0 R /Pages 2 0 R >>")),
            vec![RepeatedKey],
        ),
        (
            // A null first entry and a usable last one: read as the last (P22, #976), which
            // before #976 was refused ("catalog /Pages is not a reference"); its one-entry
            // control is `intact`.
            "repeat-catalog-pages-null-first",
            file(catalog("<< /Type /Catalog /Pages null /Pages 2 0 R >>")),
            vec![RepeatedKey],
        ),
        (
            "repeat-catalog-type",
            file(catalog("<< /Type /Catalog /Type /Catalog /Pages 2 0 R >>")),
            vec![RepeatedKey],
        ),
        (
            "repeat-root-type",
            file(root(
                "<< /Type /Pages /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
            )),
            vec![RepeatedKey],
        ),
        (
            "repeat-root-kids",
            file(root(
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Kids [3 0 R 4 0 R] /Count 2 >>",
            )),
            vec![RepeatedKey],
        ),
        (
            // As above for the root's `/Kids` (before #976, "page tree /Kids is not an array").
            "repeat-root-kids-null-first",
            file(root(
                "<< /Type /Pages /Kids null /Kids [3 0 R 4 0 R] /Count 2 >>",
            )),
            vec![RepeatedKey],
        ),
        (
            "repeat-root-count",
            file(root(
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /Count 2 >>",
            )),
            vec![RepeatedKey],
        ),
        (
            "repeat-kid-type",
            file(with(vec![
                CATALOG,
                PAGES,
                PAGE,
                "<< /Type /Page /Type /Page >>",
            ])),
            vec![RepeatedKey],
        ),
        (
            "repeat-kid-kids",
            file(with(vec![
                CATALOG,
                PAGES,
                PAGE,
                "<< /Parent 2 0 R /Kids null /Kids null >>",
            ])),
            vec![UntypedPage, RepeatedKey],
        ),
        // A typed kid's `/Kids` decides nothing, so it is not read.
        (
            "repeat-kid-kids-typed",
            file(with(vec![
                CATALOG,
                PAGES,
                PAGE,
                "<< /Type /Page /Kids null /Kids null >>",
            ])),
            vec![],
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
        let doc = Document::open_slice(&data, &Limits::default())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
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

/// ADR 0039 point 3: `/Root` comes from the newest trailer only. An update trailer whose `/Root`
/// is absent (`update-no-root`), not a reference (`update-root-integer`, `/Root null`) or a
/// direct catalog dictionary (naming the older page tree, or a page tree of 3 pages the update
/// adds) is refused with the error of a chain with no `/Root`, where before ADR 0039 the first
/// three opened as 2 pages with `TrailerEntryFallback`. The near miss `update-with-root` (an
/// update with its own `/Root`) opens, as in `cases()`.
#[test]
fn root_comes_from_the_newest_trailer_only() {
    let refused = |name: &str, data: Option<Vec<u8>>| {
        let err = Document::open_slice(&data.expect("fixture"), &Limits::default()).map(|_| ());
        assert_eq!(
            err,
            Err(jpdf_engine::EngineError::Malformed {
                what: "trailer /Root is not a reference",
                offset: None,
            }),
            "{name}"
        );
    };
    refused("update-no-root", update(file(Shape::default()), "/Size 5"));
    refused(
        "update-root-integer",
        update(file(Shape::default()), "/Size 5 /Root 7"),
    );
    refused(
        "update-root-null",
        update(file(Shape::default()), "/Size 5 /Root null"),
    );
    // A repeated /Root whose last entry is not a reference is no /Root (P22, #976), in an
    // update and in a file of one section; its first entry, a reference, is not read.
    refused(
        "update-duplicate-root-unusable-last",
        update(file(Shape::default()), "/Size 5 /Root 1 0 R /Root 7"),
    );
    refused(
        "duplicate-root-unusable-last",
        Some(file(trailer("/Size 5 /Root 1 0 R /Root 7"))),
    );
    refused(
        "update-root-dict",
        update(
            file(Shape::default()),
            "/Size 5 /Root << /Type /Catalog /Pages 2 0 R >>",
        ),
    );
    let three = "<< /Type /Pages /Kids [6 0 R 7 0 R 8 0 R] /Count 3 >>";
    let page = "<< /Type /Page /Parent 5 0 R /MediaBox [0 0 300 300] >>";
    refused(
        "update-root-dict-new-tree",
        update_objects(
            file(Shape::default()),
            5,
            &[three, page, page, page],
            "/Size 9 /Root << /Type /Catalog /Pages 5 0 R >>",
        ),
    );
    // Near miss: the same update with a catalog object of its own as /Root opens its 3 pages.
    let data = update_objects(
        file(Shape::default()),
        5,
        &[three, page, page, page, "<< /Type /Catalog /Pages 5 0 R >>"],
        "/Size 10 /Root 9 0 R",
    );
    let doc = Document::open_slice(&data.expect("fixture"), &Limits::default()).expect("opens");
    assert_eq!(doc.page_count(), 3);
    assert!(doc.recovery().is_intact());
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
        let err = Document::open_slice(&data.expect("fixture"), &Limits::default()).map(|_| ());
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
        let doc = Document::open_slice(&data.expect("fixture"), &Limits::default())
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
/// `max_objects_per_job` that opens the file, minus one, stops at that resolve.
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
            max_objects_per_job: n,
            ..Limits::default()
        };
        Document::open_slice(&data, &limits).map(|d| d.recovery())
    };
    let n = (1..1000).find(|n| open(*n).is_ok()).expect("opens");
    assert_eq!(open(n), Ok(Recovery::with_tolerances(Tolerances::NONE)));
    assert_eq!(
        open(n - 1),
        Err(jpdf_engine::EngineError::LimitExceeded("objects per job"))
    );
    // Without the indirect `/Type`, the same limit opens the file: the failure is the report
    // read's.
    let direct = file(with(vec![CATALOG, PAGES, PAGE, PAGE, "/Catalog"]));
    let limits = Limits {
        max_objects_per_job: n - 1,
        ..Limits::default()
    };
    assert!(Document::open_slice(&direct, &limits).is_ok());
}

/// Every kind the open can set has a fixture that sets it, so a kind no reader sets fails
/// here. jpdf-crypt's kinds are not on the open's path until #581 wires the handler in; its own
/// tests set them (`permissions_are_the_low_32_bits`, and the engine table's
/// `rows_read_as_the_engines_agree` for the four of ADR 0033 Decision point 5, and `r234_table`'s
/// `rows_read_as_the_engines_agree` for `UserFieldShort` and the revision 4 `CryptFilterLength`).
/// Nor is jpdf-filters' kind: nothing on the open's path decodes a stream yet; its engine table
/// test sets it (`crates/jpdf-filters/tests/engine_table.rs`).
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
        .filter(|k| {
            ![
                Tolerance::PermissionsOutOfRange,
                Tolerance::PasswordFieldLong,
                Tolerance::OwnerFieldShort,
                Tolerance::PermsLength,
                Tolerance::CryptFilterLength,
                Tolerance::UserFieldShort,
                Tolerance::FilterEodMissing,
            ]
            .contains(k)
        })
        .collect();
    assert_eq!(set.iter().collect::<Vec<_>>(), open_kinds);
}
