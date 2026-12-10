//! The rebuild started by the chain read and by an entry the open uses (ADR 0021 points 2 to 4).
//! Spec: specs/core/rebuild.md.
//!
//! Each fixture's page count is what qpdf 12.4.2 (`qpdf --show-npages`), mutool 1.28.6
//! (`mutool info`, Pages) and pdfinfo 26.11.0 (poppler, Pages) give for it, run on 2026-12-07
//! and again on 2026-12-08 (with ADR 0040's fixtures, #1032) as external programs
//! (CONSTITUTION 16) on the bytes `JPDF_REBUILD_DUMP=<dir>` writes; the comment on each row
//! says where an engine differs.

use std::fmt::Write as _;

use jpdf_engine::{Document, EngineError, Limits, RebuildCause, Recovery, Tolerance, Tolerances};

const HEADER: &str = "%PDF-1.7\n";

/// `n 0 obj body endobj`.
fn obj(n: u32, body: &str) -> String {
    format!("{n} 0 obj\n{body}\nendobj\n")
}

/// Object `n`: a page tree node with `kids` (numbers of page objects) and a correct `/Count`.
fn pages(n: u32, kids: &[u32]) -> String {
    let mut list = String::new();
    for k in kids {
        let _ = write!(list, "{k} 0 R ");
    }
    obj(
        n,
        &format!("<< /Type /Pages /Kids [{list}] /Count {} >>", kids.len()),
    )
}

fn page(n: u32, parent: u32) -> String {
    obj(n, &format!("<< /Type /Page /Parent {parent} 0 R >>"))
}

/// Catalog 1, page tree 2 with `count` pages numbered from 3.
fn body(count: u32) -> String {
    let kids: Vec<u32> = (3..count.saturating_add(3)).collect();
    let mut out = obj(1, "<< /Type /Catalog /Pages 2 0 R >>") + &pages(2, &kids);
    for k in kids {
        out += &page(k, 2);
    }
    out
}

/// Appended to a fixture with no `startxref`: qpdf drops an object that ends the file.
const EOF: &str = "%%EOF\n";

/// The page count and the whole report, or the error, for `text`, with [`EOF`] appended when
/// it has no `startxref`; writes those bytes to `$JPDF_REBUILD_DUMP/<name>.pdf` when that is
/// set, for the engine runs above.
fn open_as(name: &str, text: &str, limits: &Limits) -> Result<(usize, Recovery), EngineError> {
    let mut bytes = text.as_bytes().to_vec();
    if !text.contains("startxref") {
        bytes.extend(EOF.as_bytes());
    }
    open_bytes(name, &bytes, limits)
}

/// [`open_as`] on `bytes` exactly as given, for a fixture whose value runs to the end of the
/// file (ADR 0040 rule 5).
fn open_bytes(name: &str, bytes: &[u8], limits: &Limits) -> Result<(usize, Recovery), EngineError> {
    if let Some(dir) = std::env::var_os("JPDF_REBUILD_DUMP") {
        let path = std::path::Path::new(&dir).join(format!("{name}.pdf"));
        std::fs::write(path, bytes).ok();
    }
    Document::open_slice(bytes, limits).map(|d| (d.page_count(), d.recovery()))
}

/// The chain read's error for `text` with no `startxref` (`open_as` appends [`EOF`]).
fn no_startxref(text: &str) -> Result<(usize, Recovery), EngineError> {
    malformed("startxref not found", text.len().saturating_add(EOF.len()))
}

fn open(name: &str, text: &str) -> Result<(usize, Recovery), EngineError> {
    open_as(name, text, &Limits::default())
}

fn rebuilt(pages: usize, cause: RebuildCause) -> Result<(usize, Recovery), EngineError> {
    Ok((pages, Recovery::new(Some(cause), Tolerances::NONE)))
}

fn malformed(what: &'static str, offset: usize) -> Result<(usize, Recovery), EngineError> {
    Err(EngineError::Malformed {
        what,
        offset: Some(offset),
    })
}

/// A classic table for objects 0 to `n` at `offsets`, its trailer and `startxref`.
fn xref(offsets: &[usize], trailer: &str, at: usize) -> String {
    let mut out = format!(
        "xref\n0 {}\n0000000000 65535 f\r\n",
        offsets.len().saturating_add(1)
    );
    for o in offsets {
        let _ = write!(out, "{o:010} 00000 n\r\n");
    }
    out + &format!("trailer\n<< {trailer} >>\nstartxref\n{at}\n%%EOF\n")
}

/// Offsets of each `N 0 obj` in `text`, for objects 1 to `n`.
fn offsets(text: &str, n: u32) -> Vec<usize> {
    (1..=n)
        .map(|k| {
            text.find(&format!("\n{k} 0 obj"))
                .map_or(0, |i| i.saturating_add(1))
        })
        .collect()
}

/// One fixture per cause the chain read gives (ADR 0021 point 2), each opened by the rebuild
/// with the catalog its trailer names. All three engines read 2 pages from each.
#[test]
fn each_chain_cause_starts_the_rebuild() {
    let objects = HEADER.to_owned() + &body(2);
    let table_at = objects.len();
    let good = objects.clone() + &xref(&offsets(&objects, 4), "/Size 5 /Root 1 0 R", table_at);
    assert_eq!(open("intact", &good), Ok((2, Recovery::default())));
    // No `startxref`: the file ends after the trailer.
    let cut = good.find("startxref").unwrap_or(0);
    let cut_file = good.get(..cut).unwrap_or_default();
    assert_eq!(
        open("no-startxref", cut_file),
        rebuilt(2, RebuildCause::NoStartxref)
    );
    // `startxref` past the end, and at the catalog's header.
    let past = good.replace(&format!("startxref\n{table_at}\n"), "startxref\n99999\n");
    assert_eq!(
        open("startxref-past-end", &past),
        rebuilt(2, RebuildCause::NoSectionAtOffset)
    );
    // A section that fails to parse: an entry with a bad keyword.
    let bad = good.replacen(" 00000 n\r\n", " 00000 x\r\n", 1);
    assert_eq!(
        open("bad-entry", &bad),
        rebuilt(2, RebuildCause::BadSection)
    );
    // A `/Prev` loop: the section names itself.
    let looped = good.replace(
        "/Size 5 /Root 1 0 R",
        &format!("/Size 5 /Root 1 0 R /Prev {table_at}"),
    );
    assert_eq!(
        open("prev-loop", &looped),
        rebuilt(2, RebuildCause::PrevLoop)
    );
    // Overlapping sections: the older section's trailer holds a string that encloses the
    // newer section, which `/Prev` reaches first. The older table lists every object and both
    // trailers name the catalog; the engines don't take overlap as damage and read the chain.
    let old_at = objects.len();
    let full = xref(&offsets(&objects, 4), "", 0);
    let table = full
        .get(..full.find("trailer").unwrap_or(0))
        .unwrap_or_default();
    let mut overlap = objects.clone() + table + "trailer\n<< /Size 5 /Root 1 0 R /X (\n";
    let new_at = overlap.len();
    overlap += &format!(
        "xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 5 /Root 1 0 R /Prev {old_at} >>\n) >>\nstartxref\n{new_at}\n%%EOF\n"
    );
    assert_eq!(
        open("sections-overlap", &overlap),
        rebuilt(2, RebuildCause::SectionsOverlap)
    );
}

/// ADR 0021 rows 1 and 2: no table and no trailer, `/Pages` defined twice: the last definition
/// wins, with the catalog found as the `/Type /Catalog` object (row 9). qpdf and mutool read 2
/// then 1 page; pdfinfo fails on both (no trailer).
#[test]
fn the_last_definition_of_a_number_wins() {
    let mut later = HEADER.to_owned() + &obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    later += &pages(2, &[3]);
    later += &page(3, 2);
    later += &page(4, 2);
    later += &pages(2, &[3, 4]);
    assert_eq!(
        open("later-pages-2-kids", &later),
        rebuilt(2, RebuildCause::NoStartxref)
    );
    let mut earlier = HEADER.to_owned() + &obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    earlier += &pages(2, &[3, 4]);
    earlier += &page(3, 2);
    earlier += &page(4, 2);
    earlier += &pages(2, &[3]);
    assert_eq!(
        open("earlier-pages-2-kids", &earlier),
        rebuilt(1, RebuildCause::NoStartxref)
    );
}

/// The root (ADR 0021 point 4): the newest trailer whose `/Root` is a catalog or has `/Pages`
/// (row 8), else the last `/Type /Catalog` object, else the last untyped dictionary with
/// `/Pages`; a trailer `/Root` that is neither is passed over.
#[test]
fn the_root_comes_from_the_newest_usable_trailer() {
    // Two catalogs, 1 (one page) and 5 (two pages); the trailers name 1, then 5.
    let mut two = HEADER.to_owned() + &body(1);
    two += "trailer\n<< /Size 4 /Root 1 0 R >>\n";
    two += &obj(5, "<< /Type /Catalog /Pages 6 0 R >>");
    two += &pages(6, &[7, 8]);
    two += &page(7, 6);
    two += &page(8, 6);
    // Row 8: all three engines read 2.
    let newer = two.clone() + "trailer\n<< /Size 9 /Root 5 0 R >>\n";
    assert_eq!(
        open("newest-trailer", &newer),
        rebuilt(2, RebuildCause::NoStartxref)
    );
    // The newest trailer names a page, not a root: the older trailer's catalog 1 is used (ADR
    // 0021 point 4). The engines take the newest trailer's `/Root` only: qpdf and pdfinfo
    // fail, mutool reads 0 pages.
    let unusable = two.clone() + "trailer\n<< /Size 9 /Root 7 0 R >>\n";
    assert_eq!(
        open("newest-root-is-a-page", &unusable),
        rebuilt(1, RebuildCause::NoStartxref)
    );
    // No trailer: the last `/Type /Catalog` object, 5. qpdf and mutool read 2.
    assert_eq!(
        open(
            "last-catalog",
            &two.replace("trailer\n<< /Size 4 /Root 1 0 R >>\n", "")
        ),
        rebuilt(2, RebuildCause::NoStartxref)
    );
}

/// The third fallback: no trailer and no `/Type /Catalog` object, the last dictionary with a
/// `/Pages` entry and no `/Type`. Near miss: with any `/Type` it is not a root, and the error
/// that started the rebuild is returned. The engines don't take it: qpdf and pdfinfo fail on
/// both, mutool reads 0 pages; ADR 0021 point 4 adds this fallback.
#[test]
fn an_untyped_dictionary_with_pages_is_the_last_fallback() {
    let mut untyped = HEADER.to_owned() + &obj(1, "<< /Pages 2 0 R >>");
    untyped += &pages(2, &[3]);
    untyped += &page(3, 2);
    // jpdf-cos reads the untyped catalog as a tolerance of its own.
    assert_eq!(
        open("untyped-catalog", &untyped),
        Ok((
            1,
            Recovery::new(
                Some(RebuildCause::NoStartxref),
                Tolerances::of(&[Tolerance::CatalogType])
            )
        ))
    );
    let typed = untyped.replace("<< /Pages 2 0 R >>", "<< /Type /Other /Pages 2 0 R >>");
    assert_eq!(open("other-type-catalog", &typed), no_startxref(&typed));
}

/// A file with no root anywhere can't be repaired: the chain read's error is returned, as
/// before #1032. qpdf and pdfinfo fail on both, mutool reads 0 pages.
#[test]
fn a_file_with_no_root_returns_the_chain_error() {
    let text = HEADER.to_owned() + &pages(2, &[3]) + &page(3, 2);
    assert_eq!(open("no-root", &text), no_startxref(&text));
    // A trailer whose `/Root` resolves to nothing in the table.
    let dangling = text.clone() + "trailer\n<< /Root 9 0 R >>\n";
    assert_eq!(open("dangling-root", &dangling), no_startxref(&dangling));
}

/// A header inside an object that parsed (a string, stream data) is not a definition; a header
/// whose object fails to parse is, and replaces an earlier one of its number (ADR 0021 point 4;
/// specs/core/rebuild.md items 3 and 4).
#[test]
fn only_parsed_objects_are_definitions() {
    let catalog = obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    // The string holds a later `2 0 obj` with two kids: not found. qpdf and mutool: 1;
    // pdfinfo fails (no trailer).
    let in_string = HEADER.to_owned()
        + &catalog
        + &pages(2, &[3])
        + &page(3, 2)
        + &obj(
            5,
            "(2 0 obj << /Type /Pages /Kids [3 0 R 3 0 R] /Count 2 >>)",
        );
    assert_eq!(
        open("header-in-string", &in_string),
        rebuilt(1, RebuildCause::NoStartxref)
    );
    // The same in stream data, with an indirect `/Length` the scan can't read: the data runs
    // to `endstream`. The embedded `2 0 obj` lists two distinct pages, so each engine's count
    // shows which definition it used (S1.9): mutool reads 1 (the object before the stream),
    // qpdf 2 (it takes the header in the stream data), pdfinfo fails (no trailer). jpdf reads
    // it as mutool does (ADR 0021 point 4: stream data is skipped).
    let in_stream = HEADER.to_owned()
        + &catalog
        + &pages(2, &[3])
        + &page(3, 2)
        + &page(4, 2)
        + "5 0 obj\n<< /Length 6 0 R >>\nstream\n2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>\nendstream\nendobj\n";
    assert_eq!(
        open("header-in-stream", &in_stream),
        rebuilt(1, RebuildCause::NoStartxref)
    );
    // A later `2 0 obj` that fails to parse (a keyword as a dictionary value) is the
    // definition of 2, so the page tree is malformed. All three engines fail on it.
    let failed =
        HEADER.to_owned() + &catalog + &pages(2, &[3]) + &page(3, 2) + "2 0 obj\n<< /Kids endobj\n";
    assert_eq!(
        open("failed-later-definition", &failed),
        malformed("unexpected keyword", failed.rfind(" endobj").unwrap_or(0))
    );
}

/// After an object that fails to parse, the scan resumes where the parse stopped: a header
/// whose `obj` is the failing token is found (specs/core/rebuild.md item 3). mutool reads 1;
/// qpdf and pdfinfo fail.
#[test]
fn a_header_right_after_a_failed_object_is_found() {
    let text = HEADER.to_owned()
        + "9 0 obj\n[ 1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n"
        + &pages(2, &[3])
        + &page(3, 2);
    assert_eq!(
        open("after-failed-array", &text),
        rebuilt(1, RebuildCause::NoStartxref)
    );
}

/// ADR 0021 point 3: until #568's design, a rebuilt document with `/Encrypt` in any trailer the
/// scan finds, or in a cross-reference stream's dictionary, is unsupported, null values aside.
/// A refusal on the safe side: qpdf and mutool read all five files as 1 page (R2.6), qpdf as
/// unencrypted; pdfinfo reads 1 page from `encrypt-older-trailer`, `encrypt-xref-stream-cut`
/// and `encrypt-null`, and fails on `encrypt-xref-stream` and `encrypt-other-stream`.
#[test]
fn the_scan_refuses_encrypt() {
    let text = HEADER.to_owned() + &body(1);
    let enc = Err(EngineError::Unsupported("encrypted documents"));
    let older = text.clone()
        + "trailer\n<< /Root 1 0 R /Encrypt 9 0 R >>\n"
        + "trailer\n<< /Root 1 0 R >>\n";
    assert_eq!(open("encrypt-older-trailer", &older), enc);
    let xref_stream =
        text.clone() + "8 0 obj\n<< /Type /XRef /Encrypt 9 0 R /Length 0 >>\nstream\n\nendstream\n";
    assert_eq!(open("encrypt-xref-stream", &xref_stream), enc);
    // The same stream cut before its `endstream` (a truncated encrypted file, R1.1), refused on
    // the safe side: mutool names its encryption object and reads 1 page (the object is
    // missing); qpdf and pdfinfo read 1 page, unencrypted.
    let cut = text.clone()
        + "8 0 obj\n<< /Type /XRef /Encrypt 9 0 R /Root 1 0 R /Length 100 >>\nstream\nabcdef";
    assert_eq!(open("encrypt-xref-stream-cut", &cut), enc);
    // Near misses: a null value is no entry (§7.3.7), and a stream that is not `/Type /XRef`
    // is not a trailer.
    let null = text.clone() + "trailer\n<< /Root 1 0 R /Encrypt null >>\n";
    assert_eq!(
        open("encrypt-null", &null),
        rebuilt(1, RebuildCause::NoStartxref)
    );
    let other =
        text.clone() + "8 0 obj\n<< /Type /X /Encrypt 9 0 R /Length 0 >>\nstream\n\nendstream\n";
    assert_eq!(
        open("encrypt-other-stream", &other),
        rebuilt(1, RebuildCause::NoStartxref)
    );
    // A trailer dictionary that fails to parse is no trailer, so its `/Encrypt` refuses
    // nothing (specs/core/rebuild.md, Security). qpdf, mutool and pdfinfo read it as 1 page,
    // qpdf and pdfinfo as unencrypted; mutool names the encryption object (9 is missing).
    let failed = text + "trailer\n<< /Root 1 0 R /Encrypt 9 0 R /X ] >>\n";
    assert_eq!(
        open("encrypt-in-failed-trailer", &failed),
        rebuilt(1, RebuildCause::NoStartxref)
    );
}

/// The bounds (ADR 0021 point 4): every definition recorded counts against
/// `max_xref_entries`, and the `/Root` of at most `max_xref_sections` trailers is kept, the
/// oldest dropped first. qpdf and mutool read the first file as 1 page; on the second, which
/// takes ADR 0021's fallback across trailers, qpdf and pdfinfo fail and mutool reads 0.
#[test]
fn the_scan_keeps_to_the_limits() {
    let text = HEADER.to_owned() + &body(1);
    let with = |entries, sections| Limits {
        max_xref_entries: entries,
        max_xref_sections: sections,
        ..Limits::default()
    };
    // Three definitions; a fourth, of number 1 again, still counts.
    let again = text.clone() + &obj(1, "<< /Type /Catalog /Pages 2 0 R >>");
    assert_eq!(
        open_as("entries-at-limit", &again, &with(4, 8)),
        rebuilt(1, RebuildCause::NoStartxref)
    );
    assert_eq!(
        open_as("entries-past-limit", &again, &with(3, 8)),
        Err(EngineError::LimitExceeded("cross-reference entries"))
    );
    // The oldest trailer names a root that is not a catalog (`/Pages` and another `/Type`,
    // which no fallback takes); two newer ones name nothing usable.
    let mut ring = HEADER.to_owned() + &obj(1, "<< /Type /Other /Pages 2 0 R >>");
    ring += &pages(2, &[3]);
    ring += &page(3, 2);
    ring += "trailer\n<< /Root 1 0 R >>\ntrailer\n<< /Root 3 0 R >>\ntrailer\n<< /Root 3 0 R >>\n";
    assert_eq!(
        open_as("roots-at-cap", &ring, &with(8, 3)),
        Ok((
            1,
            Recovery::new(
                Some(RebuildCause::NoStartxref),
                Tolerances::of(&[Tolerance::CatalogType])
            )
        ))
    );
    assert_eq!(
        open_as("roots-past-cap", &ring, &with(8, 2)),
        no_startxref(&ring)
    );
}

/// A comment outside any object runs to the end of its line, and a `/` before a keyword makes
/// it a name: neither is a header or a trailer (S1.4). Near misses: the same text right after
/// the comment's line ends, or after a name and a line break. qpdf and mutool read each count
/// below (pdfinfo fails on every file but `trailer-as-name`), except `trailer-after-name`,
/// which both read as 2 unencrypted pages (their object 9 is missing): jpdf refuses it, the
/// scan's refusal on the safe side (`the_scan_refuses_encrypt`).
#[test]
fn comments_and_names_hold_no_keywords() {
    let text = HEADER.to_owned() + &body(2);
    let commented = text.clone() + "% 2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n";
    assert_eq!(
        open("header-in-comment", &commented),
        rebuilt(2, RebuildCause::NoStartxref)
    );
    let after = text.clone() + "% x\n" + &pages(2, &[3]);
    assert_eq!(
        open("header-after-comment", &after),
        rebuilt(1, RebuildCause::NoStartxref)
    );
    // A `/trailer` name before a dictionary whose `/Root` names a one-page catalog 5 (R2.2):
    // jpdf, qpdf and pdfinfo read 2 pages (the `trailer` before it decides), mutool 1 (it
    // reads the name as a trailer).
    let name = text.clone()
        + &obj(5, "<< /Type /Catalog /Pages 6 0 R >>")
        + &pages(6, &[3])
        + "trailer\n<< /Root 1 0 R >>\n/trailer << /Root 5 0 R >>\n";
    assert_eq!(
        open("trailer-as-name", &name),
        rebuilt(2, RebuildCause::NoStartxref)
    );
    let after_name = text.clone() + "/x\ntrailer << /Encrypt 9 0 R >>\n";
    assert_eq!(
        open("trailer-after-name", &after_name),
        Err(EngineError::Unsupported("encrypted documents"))
    );
    let number_name = text.clone() + "/2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n";
    assert_eq!(
        open("header-number-as-name", &number_name),
        rebuilt(2, RebuildCause::NoStartxref)
    );
}

/// ADR 0022 point 5 over the scan's trailers (ADR 0021 point 3; S1.5): the newest trailer with
/// an `/Encrypt` key decides, so a null there, when the newest trailer's `/Root` is a
/// reference, leaves an older `/Encrypt` unread; a cross-reference stream's dictionary counts as
/// a trailer. Each entry is the one `Dict::get` reads (P22, #976: a repeated key's last), so
/// `/Root` twice and `/Encrypt null` twice decide as their last entries alone do (before #976
/// both were near misses, refused). Near misses: no `/Root`, a `/Root` that is not a reference
/// (alone, or as the last of two), a last `/Encrypt` value after a null, a newer non-null value.
/// Engine readings (R2.3, the
/// `/Encrypt` object 9 is missing in every file): qpdf and pdfinfo read each as 1 unencrypted
/// page, except that qpdf fails on `null-root-not-ref` (no `/Root` dictionary) and pdfinfo
/// reports the missing object 9 on `null-no-root`, `null-root-not-ref` and `value-over-null`;
/// mutool reads 1 page from each but keeps `/Encrypt 9 0 R` in its trailer and names the
/// encryption object, so it ignores the deciding null and opens them only because object 9 is
/// missing. ADR 0022 point 5's own table holds the engine evidence for the null; the near
/// misses are the chain read's refusals on the safe side, kept by the scan.
#[test]
fn a_newer_null_encrypt_decides_in_the_scan() {
    let text = HEADER.to_owned() + &body(1);
    let older = "trailer\n<< /Root 1 0 R /Encrypt 9 0 R >>\n";
    let enc = Err(EngineError::Unsupported("encrypted documents"));
    let null_over = Ok((
        1,
        Recovery::new(
            Some(RebuildCause::NoStartxref),
            Tolerances::of(&[Tolerance::EncryptNullOverOlder]),
        ),
    ));
    let decides = text.clone() + older + "trailer\n<< /Root 1 0 R /Encrypt null >>\n";
    assert_eq!(open("null-over-older", &decides), null_over);
    // The null in a middle trailer, the newest with one `/Root` and no `/Encrypt`.
    let middle =
        text.clone() + older + "trailer\n<< /Encrypt null >>\n" + "trailer\n<< /Root 1 0 R >>\n";
    assert_eq!(open("null-in-middle", &middle), null_over);
    // A cross-reference stream's dictionary is a trailer (R2.1, S2.7): as the newest, its lone
    // null decides; a newer one without `/Root` takes the decision from an older trailer's.
    let xref_null = text.clone()
        + older
        + "8 0 obj\n<< /Type /XRef /Root 1 0 R /Encrypt null /Length 0 >>\nstream\n\nendstream\nendobj\n";
    assert_eq!(open("xref-stream-null-newest", &xref_null), null_over);
    let xref_rootless = text.clone()
        + older
        + "trailer\n<< /Root 1 0 R /Encrypt null >>\n"
        + "8 0 obj\n<< /Type /XRef /Length 0 >>\nstream\n\nendstream\nendobj\n";
    assert_eq!(open("xref-stream-rootless-newest", &xref_rootless), enc);
    // Repeats read as their last entry (P22, #976): the scan notes no `RepeatedKey`
    // (specs/core/recovery.md).
    for (name, newest) in [
        (
            "null-two-roots",
            "trailer\n<< /Root 1 0 R /Root 1 0 R /Encrypt null >>\n",
        ),
        (
            "null-root-ref-last",
            "trailer\n<< /Root 1 /Root 1 0 R /Encrypt null >>\n",
        ),
        (
            "null-twice",
            "trailer\n<< /Root 1 0 R /Encrypt null /Encrypt null >>\n",
        ),
        (
            "null-after-value",
            "trailer\n<< /Root 1 0 R /Encrypt 9 0 R /Encrypt null >>\n",
        ),
    ] {
        assert_eq!(
            open(name, &(text.clone() + older + newest)),
            null_over,
            "{name}"
        );
    }
    for (name, newest) in [
        ("null-no-root", "trailer\n<< /Encrypt null >>\n"),
        // A `/Root` that is not a reference (S2.7).
        (
            "null-root-not-ref",
            "trailer\n<< /Root 1 /Encrypt null >>\n",
        ),
        (
            "null-root-not-ref-last",
            "trailer\n<< /Root 1 0 R /Root 1 /Encrypt null >>\n",
        ),
        (
            "value-after-null",
            "trailer\n<< /Root 1 0 R /Encrypt null /Encrypt 9 0 R >>\n",
        ),
        (
            "value-over-null",
            "trailer\n<< /Root 1 0 R /Encrypt 9 0 R >>\n",
        ),
    ] {
        let first = if name == "value-over-null" {
            "trailer\n<< /Root 1 0 R /Encrypt null >>\n"
        } else {
            older
        };
        assert_eq!(open(name, &(text.clone() + first + newest)), enc, "{name}");
    }
}

/// ADR 0021 point 4: every trailer dictionary takes a slot in the ring of `max_xref_sections`,
/// so a newer trailer without `/Root` drops the oldest's root (S1.6). qpdf, mutool and pdfinfo
/// read both files as 1 page; ADR 0021 point 4's cap is jpdf's bound.
#[test]
fn a_trailer_without_root_takes_a_slot() {
    let mut text = HEADER.to_owned() + &obj(1, "<< /Type /Other /Pages 2 0 R >>");
    text += &pages(2, &[3]);
    text += &page(3, 2);
    text += "trailer\n<< /Root 1 0 R >>\ntrailer\n<< /Size 7 >>\n";
    let with = |sections| Limits {
        max_xref_sections: sections,
        ..Limits::default()
    };
    assert_eq!(
        open_as("rootless-at-cap", &text, &with(2)),
        Ok((
            1,
            Recovery::new(
                Some(RebuildCause::NoStartxref),
                Tolerances::of(&[Tolerance::CatalogType])
            )
        ))
    );
    assert_eq!(
        open_as("rootless-past-cap", &text, &with(1)),
        no_startxref(&text)
    );
}

/// The look-back before `obj` takes any run of white space (S1.7), and at most 10 digits for
/// each number (specs/core/rebuild.md item 2): the catalog's header with 33 spaces in either
/// place, and its number with 10 digits, is found; with 11 digits it is not, and the file has
/// no root; the same for the generation (S2.8). qpdf and mutool read 1 page from both
/// white-space files; on the four digit files mutool reads 1 and qpdf fails (pdfinfo fails on
/// all six: no trailer), so the 11-digit bound is jpdf's (a `u32` has 10 digits).
#[test]
fn the_header_look_back_takes_long_white_space() {
    let text = HEADER.to_owned() + &body(1);
    let spaces = " ".repeat(33);
    for (name, header) in [
        ("space-before-generation", format!("1{spaces}0 obj")),
        ("space-before-obj", format!("1 0{spaces}obj")),
        ("ten-digit-number", "0000000001 0 obj".to_owned()),
        ("ten-digit-generation", "1 0000000000 obj".to_owned()),
    ] {
        let padded = text.replacen("1 0 obj", &header, 1);
        assert_eq!(
            open(name, &padded),
            rebuilt(1, RebuildCause::NoStartxref),
            "{name}"
        );
    }
    for (name, header) in [
        ("eleven-digit-number", "00000000001 0 obj"),
        ("eleven-digit-generation", "1 00000000000 obj"),
    ] {
        let eleven = text.replacen("1 0 obj", header, 1);
        assert_eq!(open(name, &eleven), no_startxref(&eleven), "{name}");
    }
}

/// ADR 0021 row 7: with a readable chain, its table decides, even when the file holds a later
/// definition the table never lists; once only the chain is damaged, the scan's last
/// definition does (S1.11). qpdf, mutool and pdfinfo read 2, then 1.
#[test]
fn a_readable_table_takes_precedence_over_later_definitions() {
    let objects = HEADER.to_owned() + &body(2);
    let listed = offsets(&objects, 4);
    let with_later = objects + &pages(2, &[3]);
    let table_at = with_later.len();
    let good = with_later + &xref(&listed, "/Size 5 /Root 1 0 R", table_at);
    assert_eq!(
        open("table-over-later", &good),
        Ok((2, Recovery::default()))
    );
    let damaged = good.replace(&format!("startxref\n{table_at}\n"), "startxref\n99999\n");
    assert_eq!(
        open("later-after-damage", &damaged),
        rebuilt(1, RebuildCause::NoSectionAtOffset)
    );
}

/// Stream data is skipped by a direct `/Length` that ends at `endstream` after at most 4
/// bytes of white space (specs/core/rebuild.md item 4; S2.1): a forged newer trailer with a
/// lone `/Encrypt null` inside stream data that holds `endstream` doesn't decide, so the older
/// `/Encrypt` refuses the file. Near misses, where the data runs to its first `endstream` and
/// the forged trailer is read: 5 bytes of white space after the length, a length that ends
/// elsewhere, an indirect length. qpdf, mutool and pdfinfo read all five as 2 unencrypted
/// pages (object 9 is missing), and mutool keeps `/Encrypt 9 0 R` in its trailer in all five:
/// no engine takes the forged trailer, which jpdf reads in the near misses only (#571's
/// search, specs/core/rebuild.md, Security).
#[test]
fn stream_data_holds_no_trailer() {
    let text = HEADER.to_owned() + &body(2) + "trailer\n<< /Root 1 0 R /Encrypt 9 0 R >>\n";
    let data = "x\nendstream\ntrailer\n<< /Root 1 0 R /Encrypt null >>\n";
    let stream = |length: &str, gap: &str| {
        format!("8 0 obj\n<< /Length {length} >>\nstream\n{data}{gap}endstream\nendobj\n")
    };
    let n = data.len().to_string();
    let enc = Err(EngineError::Unsupported("encrypted documents"));
    let forged = Ok((
        2,
        Recovery::new(
            Some(RebuildCause::NoStartxref),
            Tolerances::of(&[Tolerance::EncryptNullOverOlder]),
        ),
    ));
    for (name, length, gap, expected) in [
        ("forged-trailer-skipped", n.as_str(), "", &enc),
        ("forged-trailer-gap-4", n.as_str(), "\r\n\r\n", &enc),
        ("forged-trailer-gap-5", n.as_str(), "\r\n\r\n ", &forged),
        ("forged-trailer-short-length", "1", "", &forged),
        ("forged-trailer-indirect-length", "7 0 R", "", &forged),
    ] {
        let file = text.clone() + &stream(length, gap);
        assert_eq!(&open(name, &file), expected, "{name}");
    }
}

/// A `trailer` that is the failing token of an unfinished object is still read (S4.1): its
/// `/Encrypt` refuses the file, and in the unencrypted control its `/Root` (catalog 5, one
/// page) decides over the last catalog in file order (catalog 1, two pages). qpdf and pdfinfo
/// read the first file as 2 unencrypted pages, mutool as 1; all three read the control as 1
/// page (rerun on 2026-12-08; the 2026-12-07 note said they fail on it).
#[test]
fn a_trailer_after_a_failed_object_is_read() {
    let text = HEADER.to_owned() + &obj(5, "<< /Type /Catalog /Pages 6 0 R >>") + &pages(6, &[3]);
    let text = text + &body(2) + "9 0 obj\n[\n";
    let enc = text.clone() + "trailer\n<< /Root 1 0 R /Encrypt 9 0 R >>\n";
    assert_eq!(
        open("trailer-after-failed-array", &enc),
        Err(EngineError::Unsupported("encrypted documents"))
    );
    let plain = text + "trailer\n<< /Root 5 0 R >>\n";
    assert_eq!(
        open("root-after-failed-array", &plain),
        rebuilt(1, RebuildCause::NoStartxref)
    );
}

/// Catalog 5 (one page) before catalog 1 (two pages): a trailer naming 5 reads 1 page, the
/// last catalog in file order 2 (ADR 0021 point 4).
fn two_catalogs() -> String {
    HEADER.to_owned() + &obj(5, "<< /Type /Catalog /Pages 6 0 R >>") + &pages(6, &[3]) + &body(2)
}

/// ADR 0040's Verification through `Document::open` (task 3): after each failed value, a
/// `trailer` starting exactly at the point the parser reports is read. With `/Encrypt` it
/// refuses the file; in its control, without `/Encrypt`, its `/Root` (catalog 5) decides over
/// the last catalog in file order. A point one byte late misses the trailer and opens the file
/// with catalog 1, unencrypted. Rules 1 (`trailer` rejected as an array element), 2 (after a
/// `>>` and after a string rejected as a key), 3 (after a `<` and a `>` that fail to lex) and
/// 6 (a stream's data with no `endstream`, a missing end-of-line marker, and a stream refused
/// after an earlier one had no `endstream`). qpdf and mutool read every file as 1 page,
/// unencrypted (object 9 is missing; mutool names the encryption object of
/// `rule3-after-greater-than-enc`): they read each trailer, and jpdf's refusal of its
/// `/Encrypt` is ADR 0021 point 3's, on the safe side. pdfinfo reads the rule 6 data and
/// refused-stream files as 1 unencrypted page and fails on the others (no trailer found).
#[test]
fn a_trailer_at_the_resume_point_is_read() {
    let enc = Err(EngineError::Unsupported("encrypted documents"));
    for (name, failed) in [
        ("rule1-trailer-in-array", "9 0 obj [ "),
        ("rule2-after-dict-end", "9 0 obj [ >>"),
        ("rule2-after-string-key", "9 0 obj << (x)"),
        ("rule3-after-less-than", "9 0 obj <"),
        ("rule3-after-greater-than", "9 0 obj >"),
        ("rule6-no-endstream", "8 0 obj << >> stream\n"),
        ("rule6-no-eol", "8 0 obj << >> stream  "),
        (
            "rule6-refused-stream",
            "8 0 obj << >> stream\nx\n10 0 obj << >> stream\n",
        ),
    ] {
        let text = two_catalogs() + failed;
        let encrypted = text.clone() + "trailer << /Root 5 0 R /Encrypt 9 0 R >>\n";
        assert_eq!(open(&format!("{name}-enc"), &encrypted), enc, "{name}");
        let plain = text + "trailer << /Root 5 0 R >>\n";
        assert_eq!(
            open(name, &plain),
            rebuilt(1, RebuildCause::NoStartxref),
            "{name}"
        );
    }
}

/// ADR 0040's Verification through `Document::open`: after each failed value, a `1 0 obj` in
/// bytes the failed value lexed in full (a closed string, a reference's parts, a comment the
/// point is at) or swallowed (an unterminated string at the end of the file) is no header, so
/// catalog 1 stays the kept definition of 1 and the file opens with its 2 pages; with
/// `(x)` as the kept definition, the file would have no root. Rule 1's near miss: the rejected
/// `obj` is a header, and redefines 1. Rule 4's and rule 6's: without the `%`, the `obj` is
/// searched and redefines 1, so the file has no root and the chain read's error is returned.
/// qpdf and mutool read every file of the first two loops as 2 pages; on the near misses qpdf
/// reads 2, and mutool 0 (rules 1 and 4) or 2 (rule 6), where jpdf fails with the chain
/// read's error: a file lost, never a wrong page. pdfinfo fails on all (no trailer).
#[test]
fn a_header_at_or_before_the_resume_point() {
    let text = HEADER.to_owned() + &body(2);
    let catalog = rebuilt(2, RebuildCause::NoStartxref);
    for (name, failed) in [
        ("rule2-string-in-array", "9 0 obj\n[ (1 0 obj) >>\n"),
        ("rule2-string-as-key", "9 0 obj << (1 0 obj) /X 1 >>\n"),
        ("rule4-comment-after-ref", "9 0 obj [ -1 0 R% 1 0 obj (x)\n"),
        (
            "rule6-comment-after-refused-stream",
            "8 0 obj << >> stream\nx\n10 0 obj << >> stream% 1 0 obj (x)\n",
        ),
    ] {
        assert_eq!(open(name, &(text.clone() + failed)), catalog, "{name}");
    }
    // Rule 5: the value runs to the end of the file, so nothing after it is searched.
    for (name, failed) in [
        ("rule5-closed-string-at-end", "9 0 obj [ (1 0 obj)"),
        ("rule5-open-string-at-end", "9 0 obj (x 1 0 obj"),
    ] {
        let bytes = text.clone() + failed;
        assert_eq!(
            open_bytes(name, bytes.as_bytes(), &Limits::default()),
            catalog,
            "{name}"
        );
    }
    for (name, failed) in [
        ("rule1-obj-in-array", "9 0 obj [ 1 0 obj (x)\n"),
        ("rule4-no-comment", "9 0 obj [ -1 0 R 1 0 obj (x)\n"),
        (
            "rule6-no-comment",
            "8 0 obj << >> stream\nx\n10 0 obj << >> stream 1 0 obj (x)\n",
        ),
    ] {
        let redefined = text.clone() + failed;
        assert_eq!(open(name, &redefined), no_startxref(&redefined), "{name}");
    }
}

/// The chain read's causes on cross-reference streams (specs/core/rebuild.md item 1): a stream
/// whose `/Type /XRef` dictionary parsed and whose values, data or records then fail is
/// `BadSection`, and the rebuild opens the file from its objects; a `startxref` at an object
/// whose dictionary fails to parse, or that is no cross-reference stream
/// (`crates/jpdf-engine/tests/open.rs`), is `NoSectionAtOffset`. A filtered stream stays
/// unsupported, never rebuilt (ADR 0021 point 3). qpdf, mutool and pdfinfo read four
/// files as 1 page; on `xref-stream-open-array` qpdf reads 1, mutool fails (the array is not
/// closed before the end of the file) and pdfinfo fails (no trailer dictionary).
#[test]
fn a_broken_cross_reference_stream_starts_the_rebuild() {
    let objects = HEADER.to_owned() + &body(1);
    let at = objects.len();
    let stream = |dict: &str| {
        objects.clone()
            + &format!(
                "9 0 obj\n<< /Type /XRef /Size 10 /Root 1 0 R {dict} /Length 0 >>\nstream\n\nendstream\nendobj\nstartxref\n{at}\n%%EOF\n"
            )
    };
    assert_eq!(
        open("xref-stream-bad-widths", &stream("/W [1 2]")),
        rebuilt(1, RebuildCause::BadSection)
    );
    assert_eq!(
        open("xref-stream-short-data", &stream("/W [1 2 1]")),
        rebuilt(1, RebuildCause::BadSection)
    );
    // A dictionary that fails to parse (`)` as a key, an unterminated array) is no
    // cross-reference stream's dictionary: the offset holds no section (R1.1 of PR #1139).
    for (name, dict) in [
        ("xref-stream-bad-dict", "/W [1 2 1] )"),
        ("xref-stream-open-array", "/W [1 2 1"),
    ] {
        assert_eq!(
            open(name, &stream(dict)),
            rebuilt(1, RebuildCause::NoSectionAtOffset),
            "{name}"
        );
    }
    assert_eq!(
        open("xref-stream-filtered", &stream("/W [1 2 1] /Filter /AHx")),
        Err(EngineError::Unsupported("filtered cross-reference streams"))
    );
}

/// The rebuilt view's report holds only what is read from the view (specs/core/rebuild.md item
/// 6): a `#zz` name escape in a trailer, lexed by the chain read and by the scan, is dropped
/// with the chain's view, while the same escape in the catalog, which the page walk resolves
/// from the view, is noted (`NameEscape`). qpdf, mutool and pdfinfo read both files as 2 pages.
#[test]
fn the_report_holds_what_the_view_reads() {
    let file = |objects: String| {
        let table_at = objects.len();
        let trailer = "/Size 5 /Root 1 0 R /A#zz 1 /Prev (x)";
        objects.clone() + &xref(&offsets(&objects, 4), trailer, table_at)
    };
    let objects = HEADER.to_owned() + &body(2);
    assert_eq!(
        open("escape-in-failed-trailer", &file(objects.clone())),
        rebuilt(2, RebuildCause::BadSection)
    );
    let in_catalog = file(objects.replacen("/Type /Catalog", "/A#zz 1 /Type /Catalog", 1));
    assert_eq!(
        open("escape-in-catalog", &in_catalog),
        Ok((
            2,
            Recovery::new(
                Some(RebuildCause::BadSection),
                Tolerances::of(&[Tolerance::NameEscape])
            )
        ))
    );
}

/// `text` with a classic table listing objects 1 to `n` at `offsets(text, n)`, each changed by
/// `moved` (object, new offset) first, and `/Size n+1 /Root 1 0 R`.
fn listed(text: &str, n: u32, moved: &[(usize, usize)]) -> String {
    let mut at = offsets(text, n);
    for (k, o) in moved {
        if let Some(slot) = at.get_mut(k.saturating_sub(1)) {
            *slot = *o;
        }
    }
    let trailer = format!("/Size {} /Root 1 0 R", n.saturating_add(1));
    text.to_owned() + &xref(&at, &trailer, text.len())
}

/// An entry the walk uses that doesn't hold its object starts the rebuild (ADR 0021 point 2's
/// second trigger, rows 3 and 5; specs/core/rebuild.md item 1), and the scan's view replaces
/// the whole table: a later definition of the page tree (kid 4 only) that no section lists is
/// read only then (row 7). Page 3, which the first walk read, has a `#zz` name escape: that
/// walk's `NameEscape` is dropped with its view. Cases: page 4's entry at page 3's header
/// (row 3), at the end of the file and past `u32` (row 5), inside page 3's dictionary (an
/// object read before: `indirect objects overlap`), and the catalog's entry at the page tree's
/// header. The engines read the intact file as 2 pages, and differ on the damaged ones, since
/// the two page trees give each one a different reading: qpdf 12.4.2 reads 2 (it rebuilds at
/// the bad entry but keeps the page tree it read before, a merge ADR 0021 point 2 rules out)
/// except for the catalog's entry, 1 (nothing was read before); mutool 1.28.6 reads 1 at the
/// end and past `u32`, which it repairs at open, and 2 at a header or inside page 3, which it
/// doesn't check; pdfinfo 26.11.0 reads 2 except for the catalog's entry, 1. With no later
/// definition (`used-past-end-found`, `used-at-bad-token`), all three read 2.
#[test]
fn a_used_entry_that_holds_no_object_starts_the_rebuild() {
    let objects = (HEADER.to_owned() + &body(2)).replacen(
        "/Type /Page /Parent",
        "/A#zz 1 /Type /Page /Parent",
        1,
    ) + &pages(2, &[4]);
    let at = offsets(&objects, 4);
    let (tree, three) = (at[1], at[2]);
    assert_eq!(
        open("used-intact", &listed(&objects, 4, &[])),
        Ok((
            2,
            Recovery::with_tolerances(Tolerances::of(&[Tolerance::NameEscape]))
        ))
    );
    let end = listed(&objects, 4, &[]).len();
    for (name, moved) in [
        ("used-at-other-header", (4, three)),
        ("used-at-end", (4, end)),
        ("used-past-u32", (4, 9_999_999_999)),
        ("used-inside-object", (4, three.saturating_add(12))),
        ("used-catalog-at-tree", (1, tree)),
    ] {
        assert_eq!(
            open(name, &listed(&objects, 4, &[moved])),
            rebuilt(1, RebuildCause::UsedEntry),
            "{name}"
        );
    }
    // Row 5 without a later definition: the scan finds the page where it is. And page 4's
    // entry at a `)` between objects, a header that fails to lex.
    let plain = HEADER.to_owned() + &body(2);
    let end = listed(&plain, 4, &[]).len();
    assert_eq!(
        open("used-past-end-found", &listed(&plain, 4, &[(4, end)])),
        rebuilt(2, RebuildCause::UsedEntry)
    );
    let junk = plain.clone() + ")\n";
    assert_eq!(
        open("used-at-bad-token", &listed(&junk, 4, &[(4, plain.len())])),
        rebuilt(2, RebuildCause::UsedEntry)
    );
}

/// An entry nothing resolves is never checked, so a bad one changes nothing, and #78's
/// `OffsetPastEnd` is gone (ADR 0021 rows 4 and 10): object 5, unused, at the end of the file
/// or at the catalog's header, with and without a later definition of the page tree that no
/// section lists. qpdf 12.4.2 and pdfinfo 26.11.0 read all four as 2 pages; mutool 1.28.6
/// repairs the two with the entry at the end, reading 2 and, with the later definition, 1
/// (row 10), and reads the two at the catalog's header as 2.
#[test]
fn an_unused_bad_entry_changes_nothing() {
    let plain = HEADER.to_owned() + &body(2) + &obj(5, "<< >>");
    let later = plain.clone() + &pages(2, &[3]);
    for (name, text) in [("unused", &plain), ("unused-later", &later)] {
        let end = listed(text, 5, &[]).len();
        let catalog = offsets(text, 1)[0];
        for (case, moved) in [("at-end", end), ("at-catalog", catalog)] {
            assert_eq!(
                open(&format!("{name}-{case}"), &listed(text, 5, &[(5, moved)])),
                Ok((2, Recovery::default())),
                "{name} {case}"
            );
        }
    }
}

/// Page 3's `/Type` is object 6, a stream (so page 3 is read as untyped, `UntypedPage`), whose
/// `/Length` is object 5, whose entry holds no object (at page 4's header): the stream's length
/// is recovered by #571's search, so the walk reads on, and the rebuild
/// starts once it ends `Ok` or `Malformed` (a kid that is not a dictionary, a kid whose value
/// fails to parse after its header). A limit or an unsupported feature is final (ADR 0021
/// point 3): with page 4 a nested page tree, `Unsupported("nested page trees")`, where the
/// rebuilt view, whose later page tree lists page 3 alone, would open. With object 5's entry
/// right, each opens or fails without a rebuild. qpdf 12.4.2, mutool 1.28.6 and pdfinfo 26.11.0
/// read all eight files as 2 pages: none of them resolves page 3's `/Type`, so none meets the
/// bad entry, and none rejects a nested page tree.
#[test]
fn the_walk_ends_before_the_rebuild() {
    let file = |four: &str, broken: bool| {
        let text = HEADER.to_owned()
            + &obj(1, "<< /Type /Catalog /Pages 2 0 R >>")
            + &pages(2, &[3, 4])
            + &obj(3, "<< /Type 6 0 R /Parent 2 0 R >>")
            + &obj(4, four)
            + &obj(5, "2")
            + &obj(6, "<< /Length 5 0 R >>\nstream\nxx\nendstream")
            + &pages(2, &[3]);
        let four_at = offsets(&text, 4)[3];
        let moved: &[(usize, usize)] = if broken { &[(5, four_at)] } else { &[] };
        listed(&text, 6, moved)
    };
    let untyped = Tolerances::of(&[Tolerance::UntypedPage]);
    let rebuilt_one = Ok((1, Recovery::new(Some(RebuildCause::UsedEntry), untyped)));
    let page = "<< /Type /Page /Parent 2 0 R >>";
    let nested = "<< /Type /Pages /Kids [] /Count 0 >>";
    let bad_value = "<< /Type /Page ) >>";
    for (name, four, intact, damaged) in [
        (
            "walk-ok",
            page,
            Ok((2, Recovery::with_tolerances(untyped))),
            rebuilt_one.clone(),
        ),
        (
            "walk-not-dict",
            "7",
            Err(EngineError::Malformed {
                what: "page tree kid is not a dictionary",
                offset: None,
            }),
            rebuilt_one.clone(),
        ),
        (
            "walk-bad-value",
            bad_value,
            malformed(
                "unexpected delimiter",
                file(bad_value, false).find(") >>").unwrap_or(0),
            ),
            rebuilt_one.clone(),
        ),
        (
            "walk-unsupported",
            nested,
            Err(EngineError::Unsupported("nested page trees")),
            Err(EngineError::Unsupported("nested page trees")),
        ),
    ] {
        assert_eq!(
            open(&format!("{name}-intact"), &file(four, false)),
            intact,
            "{name}"
        );
        assert_eq!(open(name, &file(four, true)), damaged, "{name}");
    }
    // After an `Ok` first walk, an unsupported feature in the rebuilt view is final too: a later
    // page tree after `%%EOF` whose second kid is a nested page tree (qpdf, mutool and pdfinfo
    // print 2 pages, the table's `/Count`).
    let later = file(page, true) + &pages(2, &[3, 7]) + &obj(7, nested);
    assert_eq!(
        open("walk-ok-then-unsupported", &later),
        Err(EngineError::Unsupported("nested page trees"))
    );
    // And a limit: at the least `max_objects_per_job` that opens the damaged `walk-ok`
    // file, the rebuilt view's page; one less stops the walk of the rebuilt view, which builds
    // the open's last objects, and the limit is the answer, not the first walk's 2 pages.
    let damaged = file(page, true);
    let at = |n: usize| {
        let limits = Limits {
            max_objects_per_job: n,
            ..Limits::default()
        };
        open_as("walk-ok", &damaged, &limits)
    };
    let least = (1..1000).find(|n| at(*n).is_ok()).unwrap_or(0);
    assert_eq!(at(least), rebuilt_one);
    assert_eq!(
        at(least - 1),
        Err(EngineError::LimitExceeded("objects per job"))
    );
}

/// A file with only a cross-reference stream, whose catalog, page tree and page are compressed
/// in object stream 4 (`/Length 5 0 R`); `kid` is the page's value. With `broken`, object 5's
/// entry is at object 4's header.
fn compressed_tree(kid: &str, broken: bool) -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        kid,
    ];
    let mut head = String::new();
    let mut tail = String::new();
    for (num, value) in (1u32..).zip(objects) {
        let _ = write!(head, "{num} {} ", tail.len());
        tail += value;
        tail += "\n";
    }
    let body = head.clone() + &tail;
    let mut out = HEADER.as_bytes().to_vec();
    let four = out.len();
    out.extend(
        format!(
            "4 0 obj\n<< /Type /ObjStm /N 3 /First {} /Length 5 0 R >>\n\
             stream\n{body}\nendstream\nendobj\n",
            head.len()
        )
        .as_bytes(),
    );
    let five = out.len();
    out.extend(format!("5 0 obj\n{}\nendobj\n", body.len()).as_bytes());
    let six = out.len();
    let at = |o: usize| u32::try_from(o).unwrap_or(u32::MAX).to_be_bytes();
    let five_at = if broken { four } else { five };
    let mut records = vec![0u8, 0, 0, 0, 0, 0];
    for index in 0u8..3 {
        records.extend([2, 0, 0, 0, 4, index]);
    }
    for o in [four, five_at, six] {
        records.push(1);
        records.extend(at(o));
        records.push(0);
    }
    out.extend(
        format!(
            "6 0 obj\n<< /Type /XRef /Size 7 /W [1 4 1] /Root 1 0 R /Length {} >>\nstream\n",
            records.len()
        )
        .as_bytes(),
    );
    out.extend(&records);
    out.extend(format!("\nendstream\nendobj\nstartxref\n{six}\n%%EOF\n").as_bytes());
    out
}

/// When the scan finds no root after a used entry, the open answers what its first walk did,
/// as without the rebuild (specs/core/rebuild.md item 1; ADR 0021 point 4: a file that can't
/// be repaired reads as it did). Here the miss is object 5, the object stream's indirect
/// `/Length`, whose stream #571's search recovers, and the scan, which reads neither object
/// streams nor a `/Root` from a cross-reference stream (#578), finds no root: the walk's 1 page
/// with no rebuild, or, with a kid that is not a dictionary, the walk's error (PR #1142 R1.1).
/// qpdf 12.4.2, mutool 1.28.6 and pdfinfo 26.11.0 print 1 page for all four files (the root's
/// `/Count`, also where jpdf refuses the kid that is not a dictionary). The first walk's report
/// has the search's kind, `StreamLengthRecovered` (#980).
#[test]
fn a_rebuild_with_no_root_answers_the_first_walk() {
    let page = "<< /Type /Page /Parent 2 0 R >>";
    for broken in [false, true] {
        let name = if broken {
            "no-root-ok"
        } else {
            "no-root-ok-intact"
        };
        let kinds: &[Tolerance] = if broken {
            &[Tolerance::StreamLengthRecovered]
        } else {
            &[]
        };
        assert_eq!(
            open_bytes(name, &compressed_tree(page, broken), &Limits::default()),
            Ok((1, Recovery::with_tolerances(Tolerances::of(kinds)))),
            "{name}"
        );
        let name = if broken {
            "no-root-bad-kid"
        } else {
            "no-root-bad-kid-intact"
        };
        assert_eq!(
            open_bytes(name, &compressed_tree("7", broken), &Limits::default()),
            Err(EngineError::Malformed {
                what: "page tree kid is not a dictionary",
                offset: None,
            }),
            "{name}"
        );
    }
}

/// After a first walk that ended `Ok`, a walk of the rebuilt view that ends `Malformed` gives
/// way to the first walk's answer too (PR #1142 R2.1): [`compressed_tree`] with an unused,
/// uncompressed catalog 8 after `%%EOF`, which the scan takes as its root while the page tree
/// it names is compressed, so null in the scan's view (#578). With a kid that is not a
/// dictionary, the first walk ended `Malformed`, so the rebuilt view's error is the answer. The
/// bytes after `%%EOF` set `StartxrefLayout` in the first walk's report, and the object stream's
/// search `StreamLengthRecovered` (#980).
/// qpdf 12.4.2, mutool 1.28.6 and pdfinfo 26.11.0 print 1 page for both damaged files.
#[test]
fn a_rebuilt_walk_that_fails_after_an_ok_walk_answers_the_first() {
    let with_catalog = |kid: &str| {
        let mut out = compressed_tree(kid, true);
        out.extend(b"8 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n");
        out
    };
    let page = "<< /Type /Page /Parent 2 0 R >>";
    assert_eq!(
        open_bytes("fallback-root-ok", &with_catalog(page), &Limits::default()),
        Ok((
            1,
            Recovery::with_tolerances(Tolerances::of(&[
                Tolerance::StartxrefLayout,
                Tolerance::StreamLengthRecovered
            ]))
        ))
    );
    assert_eq!(
        open_bytes(
            "fallback-root-bad-kid",
            &with_catalog("7"),
            &Limits::default()
        ),
        Err(EngineError::Malformed {
            what: "page tree root is not a dictionary",
            offset: None,
        })
    );
}

/// ADR 0021 point 3 and row 11 (#1141): a subsection count is a claim, not a size. The intact
/// file's table with its count changed: a count past its entries (one more, one past the
/// default `max_xref_entries`, and 99 999 999) fails at the first missing entry, a
/// `BadSection` that starts the rebuild, which opens all 2 pages; never `LimitExceeded`, also
/// under a limit of 5 entries, though the count is far past it. A count short of its entries
/// reads the next entry as a subsection header and fails there, `BadSection` too, as before
/// #1141. A table that really holds more entries than the limit is refused: the intact file's
/// 5 entries open at a limit of 5 and fail at 4. qpdf 12.4.2 (`qpdf --show-npages`), mutool
/// 1.28.6 (`mutool info`) and pdfinfo 26.11.0 read every damaged file as 2 pages, on 2026-12-09
/// (`JPDF_REBUILD_DUMP`): qpdf warns "file is damaged" ("invalid xref entry (obj=5)", or "xref
/// syntax invalid" for `count-one-less`) and reconstructs; mutool says "expected trailer
/// marker" and repairs; pdfinfo prints a syntax error for `count-99999999` only.
#[test]
fn a_subsection_count_past_its_entries_is_damage() {
    let objects = HEADER.to_owned() + &body(2);
    let table_at = objects.len();
    let good = objects.clone() + &xref(&offsets(&objects, 4), "/Size 5 /Root 1 0 R", table_at);
    let entries = |max_xref_entries| Limits {
        max_xref_entries,
        ..Limits::default()
    };
    for (name, count) in [
        ("count-one-more", "6"),
        ("count-past-limit", "2097153"),
        ("count-99999999", "99999999"),
        ("count-one-less", "4"),
    ] {
        let claims = good.replacen("xref\n0 5\n", &format!("xref\n0 {count}\n"), 1);
        assert_eq!(
            open(name, &claims),
            rebuilt(2, RebuildCause::BadSection),
            "{name}"
        );
        assert_eq!(
            open_as(name, &claims, &entries(5)),
            rebuilt(2, RebuildCause::BadSection),
            "{name}"
        );
    }
    assert_eq!(
        open_as("intact", &good, &entries(5)),
        Ok((2, Recovery::default()))
    );
    assert_eq!(
        open_as("intact", &good, &entries(4)),
        Err(EngineError::LimitExceeded("cross-reference entries"))
    );
}

/// `objects` (catalog 1, page tree 2, pages 3 and 4) with one cross-reference stream section,
/// object 5, whose dictionary also holds `extra` (ISO 32000-2 §7.5.8).
fn stream_section(objects: &str, extra: &str) -> Vec<u8> {
    let at = objects.len();
    let mut records = vec![0u8, 0, 0, 0, 0, 255];
    for o in offsets(objects, 4).into_iter().chain([at]) {
        records.push(1);
        records.extend(u32::try_from(o).unwrap_or(u32::MAX).to_be_bytes());
        records.push(0);
    }
    let mut out = objects.as_bytes().to_vec();
    out.extend(
        format!(
            "5 0 obj\n<< /Type /XRef /Size 6 /W [1 4 1] /Root 1 0 R {extra} /Length {} >>\nstream\n",
            records.len()
        )
        .as_bytes(),
    );
    out.extend(records);
    out.extend(format!("\nendstream\nendobj\nstartxref\n{at}\n%%EOF\n").as_bytes());
    out
}

/// ADR 0021 point 2 and row 6 (#1141, #558 item 2): `/Prev 0` where offset 0 holds no section
/// is read as no `/Prev` (`PrevZero`): a one-section file with a table (`prev-zero`) or a
/// cross-reference stream (`prev-zero-stream`), the older section of an update
/// (`prev-zero-update`), and a file without a header whose first object is at offset 0
/// (`prev-zero-object-at-0`). On 2026-12-09 (`JPDF_REBUILD_DUMP`): qpdf 12.4.2
/// (`qpdf --show-npages`) reads the first three as 2 pages, and `qpdf --check` prints only the
/// warnings it prints for the intact file (the pages' missing `/MediaBox` and `/Resources`);
/// mutool 1.28.6 (`mutool info`) reads all four as 2 pages, after "invalid offset for previous
/// xref section" (or, without a header, "cannot find version marker") and a repair; pdfinfo
/// 26.11.0 reads all four as 2 pages with no message. qpdf fails on `prev-zero-object-at-0`
/// ("can't find PDF header", then "unable to find /Root dictionary"), as it does on the same
/// file without `/Prev 0`. Before #1141 each was rebuilt (`NoSectionAtOffset`), with the same
/// pages.
#[test]
fn prev_zero_reads_as_no_prev() {
    let prev_zero = Ok((
        2,
        Recovery::with_tolerances(Tolerances::of(&[Tolerance::PrevZero])),
    ));
    let objects = HEADER.to_owned() + &body(2);
    let table_at = objects.len();
    let at = offsets(&objects, 4);
    let one = objects.clone() + &xref(&at, "/Size 5 /Root 1 0 R /Prev 0", table_at);
    assert_eq!(open("prev-zero", &one), prev_zero);
    let stream = stream_section(&objects, "/Prev 0");
    assert_eq!(
        open_bytes("prev-zero-stream", &stream, &Limits::default()),
        prev_zero
    );
    let update_at = one.len();
    let update = one.clone()
        + &format!(
            "xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 5 /Root 1 0 R /Prev {table_at} >>\nstartxref\n{update_at}\n%%EOF\n"
        );
    assert_eq!(open("prev-zero-update", &update), prev_zero);
    let bare = body(2);
    let bare_at = bare.len();
    let first = bare.clone() + &xref(&offsets(&bare, 4), "/Size 5 /Root 1 0 R /Prev 0", bare_at);
    assert_eq!(open("prev-zero-object-at-0", &first), prev_zero);
}

/// The near misses of `prev_zero_reads_as_no_prev` (ADR 0021 point 2, #1141): in a file
/// without a header whose first section is at offset 0, `/Prev 0` is followed like any
/// `/Prev`, as before #1141. That section lists the catalog, the page tree and the pages,
/// and an update over it with only the free entry has `/Prev 0` (`prev-zero-section-at-0`):
/// the document opens intact. With that section's first entry broken
/// (`prev-zero-bad-section-at-0`), the section fails to parse, `BadSection`, and the rebuild
/// opens it. No engine follows this `/Prev 0`, on 2026-12-09 (`JPDF_REBUILD_DUMP`): qpdf
/// 12.4.2 fails on both ("can't find PDF header"; its warning that `/Size` 5 "is not one plus
/// the highest object number (0)" shows that it read the update's section alone); mutool 1.28.6
/// repairs both ("cannot find version marker") and reads 2 pages; pdfinfo 26.11.0 reads 2 pages
/// from both after "Invalid XRef entry 1" and a reconstruction. ADR 0021 point 2 follows it, as
/// main did before #1141, so a section that offset 0 reaches and the chain has not read is
/// never dropped (PR #584 R2.1; R1.1 of PR #1219).
#[test]
fn prev_zero_at_a_section_is_followed() {
    let head = "xref\n0 5\n";
    let trailer = "trailer\n<< /Size 5 /Root 1 0 R >>\n";
    let objects = body(2);
    let section_len = head
        .len()
        .saturating_add(5 * 20)
        .saturating_add(trailer.len());
    let mut table = format!("{head}0000000000 65535 f\r\n");
    for o in offsets(&objects, 4) {
        let _ = write!(table, "{:010} 00000 n\r\n", o.saturating_add(section_len));
    }
    let base = table + trailer + &objects;
    let update_at = base.len();
    let file = base
        + &format!(
            "xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 5 /Root 1 0 R /Prev 0 >>\nstartxref\n{update_at}\n%%EOF\n"
        );
    assert_eq!(
        open("prev-zero-section-at-0", &file),
        Ok((2, Recovery::default()))
    );
    let broken = file.replacen("65535 f", "65535 x", 1);
    assert_eq!(
        open("prev-zero-bad-section-at-0", &broken),
        rebuilt(2, RebuildCause::BadSection)
    );
    // The original table right after the header (or a binary comment line after it, or, with
    // no header, a line break): offset 0 reaches it past white space and comments
    // (`OffsetBeforeToken`), and it is not read yet, so it is followed (R1.1 of PR #1219), as
    // on main. No engine follows it, on 2026-12-09: qpdf 12.4.2 fails on all three (its
    // warning that `/Size` 5 "is not one plus the highest object number (0)" shows it read the
    // update alone); mutool 1.28.6 repairs all three ("invalid offset for previous xref section",
    // or "cannot find version marker") and reads 2 pages; pdfinfo 26.11.0 reads 2 pages after
    // "Invalid XRef entry 1" and a reconstruction.
    for (name, lead) in [
        ("prev-zero-table-after-header", HEADER),
        (
            "prev-zero-table-after-binary-line",
            "%PDF-1.7\n%\u{e2}\u{e3}\u{cf}\u{d3}\n",
        ),
        ("prev-zero-table-after-line-break", "\n"),
    ] {
        let objects = body(2);
        let lead_len = lead.len();
        let section_len = lead_len
            .saturating_add(head.len())
            .saturating_add(5 * 20)
            .saturating_add(trailer.len());
        let mut table = format!("{lead}{head}0000000000 65535 f\r\n");
        for o in offsets(&objects, 4) {
            let _ = write!(table, "{:010} 00000 n\r\n", o.saturating_add(section_len));
        }
        let base = table + trailer + &objects;
        let update_at = base.len();
        let file = base
            + &format!(
                "xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 5 /Root 1 0 R /Prev 0 >>\nstartxref\n{update_at}\n%%EOF\n"
            );
        assert_eq!(
            open(name, &file),
            Ok((
                2,
                Recovery::with_tolerances(Tolerances::of(&[Tolerance::OffsetBeforeToken]))
            )),
            "{name}"
        );
    }
}

/// R2.1 of PR #1219: the only table right after the header, with `/Prev 0`, reached before its
/// token (`startxref 8`, the header's line break: `prev-zero-reached-at-eol`), and the same
/// table under an update whose `/Prev` is 8 (`prev-zero-update-at-eol`). The token past the
/// header starts that table, read already, so `/Prev 0` ends the chain (`PrevZero`), and the
/// offset before the token is `OffsetBeforeToken`. On 2026-12-09 (`JPDF_REBUILD_DUMP`): qpdf
/// 12.4.2 reads both as 2 pages, warning only "extraneous whitespace seen before xref" (and the
/// warnings it prints for the intact file, the pages' missing `/MediaBox` and `/Resources`);
/// mutool 1.28.6 reads 2 pages after "invalid offset for previous xref section" and a repair;
/// pdfinfo 26.11.0 reads 2 pages with no message.
#[test]
fn prev_zero_back_to_a_table_reached_before_its_token() {
    let head = "xref\n0 5\n";
    let trailer = "trailer\n<< /Size 5 /Root 1 0 R /Prev 0 >>\n";
    let objects = body(2);
    let section_len = HEADER
        .len()
        .saturating_add(head.len())
        .saturating_add(5 * 20)
        .saturating_add(trailer.len());
    let mut table = format!("{HEADER}{head}0000000000 65535 f\r\n");
    for o in offsets(&objects, 4) {
        let _ = write!(table, "{:010} 00000 n\r\n", o.saturating_add(section_len));
    }
    let base = table + trailer + &objects;
    let eol = HEADER.len().saturating_sub(1);
    let at_eol = base.clone() + &format!("startxref\n{eol}\n%%EOF\n");
    let both = Ok((
        2,
        Recovery::with_tolerances(Tolerances::of(&[
            Tolerance::OffsetBeforeToken,
            Tolerance::PrevZero,
        ])),
    ));
    assert_eq!(open("prev-zero-reached-at-eol", &at_eol), both);
    let update_at = base.len();
    let update = base
        + &format!(
            "xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 5 /Root 1 0 R /Prev {eol} >>\nstartxref\n{update_at}\n%%EOF\n"
        );
    assert_eq!(open("prev-zero-update-at-eol", &update), both);
}
