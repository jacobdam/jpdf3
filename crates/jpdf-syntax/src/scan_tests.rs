//! The rebuild scan, called directly (ADR 0021 point 4, ADR 0040; specs/core/rebuild.md): where
//! the search resumes after a failed value (ADR 0040's Verification), the limits and the work
//! bound. crates/jpdf-engine/tests/rebuild.rs opens the same inputs through the engine (#1032),
//! with item 2, 4 and 5's fixtures.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};

use crate::doc_state::DocState;
use crate::lexer::LexBudget;
use crate::scan::{BATCH_BYTES, Rebuilt, ScanState, scan};
use crate::xref::chain_charges;
use crate::{
    CHUNK, FileBytes, Limits, ObjRef, Object, Operation, RebuildCause, SyntaxError, Tolerance,
    Tolerances, XrefDocument,
};

/// What a scan answers, compared whole: the kept definitions as `(number, offset, generation)`,
/// the root `(number, generation)` and the tolerances; `None` when no root was found.
type Outcome = Option<View>;

/// A view the scan built, as [`Outcome`] compares it.
type View = (Vec<(u32, u32, u16)>, (u32, u16), Tolerances);

fn scan_with(data: &[u8], limits: &Limits) -> (Result<Outcome, SyntaxError>, usize) {
    let state = DocState::new(LexBudget::new(data.len(), limits), BTreeMap::new(), None);
    ScanState::start(&state, limits);
    let out = scan(data.into(), limits, &state).map(|r| r.map(outcome_of));
    (out, state.budget().used())
}

fn outcome_of(r: Rebuilt) -> View {
    let entries = r
        .entries
        .iter()
        .map(|e| (e.num(), e.offset(), e.generation()))
        .collect();
    let root = match r.trailer.get(b"Root") {
        Some(Object::Ref(r)) => (r.num, r.generation),
        _ => panic!("the rebuilt trailer holds /Root"),
    };
    (entries, root, r.tolerances)
}

fn outcome(data: &[u8]) -> Result<Outcome, SyntaxError> {
    scan_with(data, &Limits::default()).0
}

/// The root the scan chose; `None` when it found none.
fn root(data: &[u8]) -> Result<Option<u32>, SyntaxError> {
    outcome(data).map(|o| o.map(|(_, (num, _), _)| num))
}

/// Where the kept definition of `num` starts.
fn offset_of(data: &[u8], num: u32) -> Option<u32> {
    let (entries, _, _) = outcome(data).ok()??;
    entries.iter().find(|e| e.0 == num).map(|e| e.1)
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// Two catalogs: object 5, then object 1, which the fallback takes as the last in file order.
/// A file whose root is 5 read it from a trailer.
const TWO: &[u8] = b"%PDF-1.7\n5 0 obj << /Type /Catalog >> endobj\n\
1 0 obj << /Type /Catalog >> endobj\n";
const ENCRYPTED: &[u8] = b"trailer << /Root 5 0 R /Encrypt 9 0 R >>\n";
const PLAIN: &[u8] = b"trailer << /Root 5 0 R >>\n";
const ENCRYPTED_ERR: SyntaxError = SyntaxError::Unsupported("encrypted documents");

/// ADR 0040's Verification for the rules whose resume point is a `trailer` keyword: each failed
/// value is followed, at its resume point exactly, by a trailer with `/Encrypt`, which refuses
/// the file (a point one byte late skips it, and the file opens as plain); its near miss without
/// `/Encrypt` takes the trailer's root, 5, where a skipped trailer gives the fallback's 1.
#[test]
fn a_trailer_at_the_resume_point_is_read() {
    let cases: [(&str, &[u8]); 7] = [
        // Rule 1: the array's parse rejects `trailer` (S4.1).
        ("rule 1", b"9 0 obj [\n"),
        // Rule 2: an unexpected `>>`; a string where a key belongs.
        ("rule 2 >>", b"9 0 obj [ >>"),
        ("rule 2 key", b"9 0 obj << (x)"),
        // Rule 3: a hex string that fails on its first byte; a lone `>`.
        ("rule 3 <", b"9 0 obj <"),
        ("rule 3 >", b"9 0 obj >"),
        // Rule 6: no `endstream` after the data; no end-of-line marker after `stream`.
        ("rule 6 data", b"8 0 obj << >> stream\n"),
        ("rule 6 eol", b"8 0 obj << >> stream  "),
    ];
    // Every case runs, so a failure names each rule it breaks.
    let wrong: Vec<&str> = cases
        .iter()
        .filter(|(_, failed)| {
            root(&cat(&[TWO, failed, ENCRYPTED])) != Err(ENCRYPTED_ERR)
                || root(&cat(&[TWO, failed, PLAIN])) != Ok(Some(5))
        })
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(wrong, Vec::<&str>::new());
}

/// The trailer at a resume point is the newest one, so its lone `/Encrypt null` decides over an
/// older trailer's value (specs/core/rebuild.md item 5) and the scan notes
/// `EncryptNullOverOlder`; a point one byte late skips it, and the older value refuses the file.
/// The near miss without the older value notes nothing.
#[test]
fn a_lone_null_at_the_resume_point_decides() {
    let null: &[u8] = b"trailer << /Root 5 0 R /Encrypt null >>\n";
    let tolerances = |data: &[u8]| outcome(data).map(|o| o.map(|(_, _, t)| t));
    let over = Tolerances::of(&[Tolerance::EncryptNullOverOlder]);
    for failed in [&b"9 0 obj [\n"[..], b"9 0 obj <", b"8 0 obj << >> stream\n"] {
        let older = cat(&[TWO, ENCRYPTED, failed, null]);
        assert_eq!(tolerances(&older), Ok(Some(over)));
        assert_eq!(
            tolerances(&cat(&[TWO, failed, null])),
            Ok(Some(Tolerances::NONE))
        );
    }
}

/// #871: a newest trailer whose `/Root` references object 0, which names no object (ISO 32000-2
/// §7.3.10), is a trailer without a `/Root` reference (`xref::root_is_ref`), so its lone null
/// decides nothing and the older value refuses the file. The near miss, object 1, the lowest
/// object number, decides.
#[test]
fn a_root_to_object_zero_decides_nothing() {
    let failed: &[u8] = b"9 0 obj [\n";
    let tolerances = |data: &[u8]| outcome(data).map(|o| o.map(|(_, _, t)| t));
    let zero: &[u8] = b"trailer << /Root 0 0 R /Encrypt null >>\n";
    let one: &[u8] = b"trailer << /Root 1 0 R /Encrypt null >>\n";
    let over = Tolerances::of(&[Tolerance::EncryptNullOverOlder]);
    assert_eq!(
        tolerances(&cat(&[TWO, ENCRYPTED, failed, zero])),
        Err(ENCRYPTED_ERR)
    );
    assert_eq!(
        tolerances(&cat(&[TWO, ENCRYPTED, failed, one])),
        Ok(Some(over))
    );
}

/// Rule 6, the refusal after an earlier stream with no `endstream` (specs/core/rebuild.md item
/// 4): the later stream is refused at the byte after its `stream`, the end-of-line marker
/// before the trailer; a scan that jumped past the rest of the file after the refusal would open
/// it as plain. Its near miss without `/Encrypt` takes the trailer's root. No trailer can start
/// at the point itself (`streamtrailer` is one token), so a point one byte late still passes
/// here: `a_header_at_or_before_the_resume_point`'s `rule 6 refused` case pins it exactly.
#[test]
fn a_trailer_after_a_refused_stream_is_read() {
    let cut: &[u8] = b"8 0 obj << >> stream\nx\n10 0 obj << >> stream\n";
    assert_eq!(root(&cat(&[TWO, cut, ENCRYPTED])), Err(ENCRYPTED_ERR));
    assert_eq!(root(&cat(&[TWO, cut, PLAIN])), Ok(Some(5)));
}

/// ADR 0040's Verification for the rules whose resume point must not be searched back from, or
/// must be searched from exactly: after the catalog 1 (and object 5), each failed value holds
/// or is followed by `1 0 obj`. The case keeps the catalog as the kept definition of 1; its near
/// miss, which differs by the rule's condition, redefines 1 at the header in it.
#[test]
fn a_header_at_or_before_the_resume_point() {
    let cases: [(&str, &[u8], &[u8]); 8] = [
        // Rule 1: the rejected `obj` is found as the next header, so here the case is the
        // second file, which redefines 1; the first file's `objx` is no header.
        ("rule 1", b"9 0 obj [ 1 0 objx\n", b"9 0 obj [ 1 0 obj\n"),
        // Rule 2: R5.1's input, the closed string not searched again; without the string,
        // `obj` is rule 1's rejected keyword.
        (
            "rule 2 R5.1",
            b"9 0 obj\n[ (1 0 obj) >>\n",
            b"9 0 obj\n[ 1 0 obj >>\n",
        ),
        // Rule 2: a string rejected as a key; an integer rejected as a key, after which the
        // header is searched.
        (
            "rule 2 key",
            b"9 0 obj << (1 0 obj) /X 1 >>\n",
            b"9 0 obj << 1 0 obj /X 1 >>\n",
        ),
        // Rule 4: after the `R` the comment is skipped; a point one byte late finds its `obj`.
        (
            "rule 4",
            b"9 0 obj [ -1 0 R% 1 0 obj (x)\n",
            b"9 0 obj [ -1 0 R 1 0 obj (x)\n",
        ),
        // Rule 5: the end of the file inside an array, after a closed string; inside an
        // unterminated string.
        ("rule 5 [", b"9 0 obj [ (1 0 obj)", b"9 0 obj [ 1 0 obj"),
        ("rule 5 (", b"9 0 obj (x 1 0 obj", b"9 0 obj (x) 1 0 obj"),
        // Rule 6: the data after a missing `endstream` is searched from its first byte.
        (
            "rule 6 data",
            b"8 0 obj << >> stream\n% 1 0 obj (x)\n",
            b"8 0 obj << >> stream\n1 0 obj (x)\n",
        ),
        // Rule 6: the refused stream's point is the byte after `stream`, here the `%`.
        (
            "rule 6 refused",
            b"8 0 obj << >> stream\nx\n10 0 obj << >> stream% 1 0 obj (x)\n",
            b"8 0 obj << >> stream\nx\n10 0 obj << >> stream 1 0 obj (x)\n",
        ),
    ];
    let catalog = offset_of(TWO, 1);
    assert_eq!(catalog, Some(45));
    // Every case runs, so a failure names each rule it breaks.
    let mut wrong = Vec::new();
    for (name, keeps, redefines) in cases {
        let kept = cat(&[TWO, keeps]);
        if offset_of(&kept, 1) != catalog || root(&kept) != Ok(Some(1)) {
            wrong.push(format!("{name}: kept"));
        }
        let header = cat(&[TWO, redefines]);
        let at = header
            .windows(7)
            .rposition(|w| w == b"1 0 obj")
            .and_then(|at| u32::try_from(at).ok());
        if offset_of(&header, 1) != at {
            wrong.push(format!("{name}: redefined"));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// Every header counts against `max_xref_entries`, a later definition of a number too, and the
/// ring keeps the `/Root` of the newest `max_xref_sections` trailers, a trailer without
/// `/Root` taking a slot (specs/core/rebuild.md, Limits): each at the limit and one under.
#[test]
fn the_scan_keeps_to_the_limits() {
    let four = cat(&[
        TWO,
        b"1 0 obj << /Type /Catalog >> endobj\n2 0 obj 7 endobj\n",
    ]);
    let entries = |n| Limits {
        max_xref_entries: n,
        ..Limits::default()
    };
    assert!(scan_with(&four, &entries(4)).0.is_ok());
    assert_eq!(
        scan_with(&four, &entries(3)).0,
        Err(SyntaxError::LimitExceeded("cross-reference entries"))
    );
    let sections = |n| Limits {
        max_xref_sections: n,
        ..Limits::default()
    };
    let rooted = |data: &[u8], n| scan_with(data, &sections(n)).0.map(|o| o.map(|o| o.1.0));
    // The oldest trailer names 5; two newer ones name a page.
    let page = b"3 0 obj << /Type /Page >> endobj\ntrailer << /Root 3 0 R >>\n";
    let three = cat(&[TWO, PLAIN, page, b"trailer << /Root 3 0 R >>\n"]);
    assert_eq!(rooted(&three, 3), Ok(Some(5)));
    assert_eq!(rooted(&three, 2), Ok(Some(1)));
    let without = cat(&[TWO, PLAIN, b"trailer << /Size 1 >>\n"]);
    assert_eq!(rooted(&without, 2), Ok(Some(5)));
    assert_eq!(rooted(&without, 1), Ok(Some(1)));
}

/// A catalog and a one-page tree, with no trailer: the scan's fallback finds the root.
const ROOT: &[u8] = b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n3 0 obj << /Type /Page >> endobj\n";

fn hostile(unit: &[u8], n: usize) -> Vec<u8> {
    let mut data = ROOT.to_vec();
    for _ in 0..n {
        data.extend(unit);
    }
    data
}

/// Bytes the scan charged, for a file whose root it finds.
fn charged(data: &[u8]) -> usize {
    let (out, used) = scan_with(data, &Limits::default());
    assert!(matches!(out, Ok(Some(_))), "{out:?}");
    used
}

/// The scan's answer at a budget of exactly `slack` bytes.
fn within(data: &[u8], slack: usize) -> Result<usize, SyntaxError> {
    let limits = Limits {
        lex_budget_factor: 0,
        lex_budget_slack: slack,
        ..Limits::default()
    };
    let (out, used) = scan_with(data, &limits);
    out.map(|_| used)
}

/// Every `Ok` comes after a budget check of every byte charged: a budget of exactly the bytes
/// the scan charged answers, one less is the budget's error.
fn assert_exact_budget(data: &[u8]) {
    let used = charged(data);
    assert_eq!(within(data, used), Ok(used));
    assert_eq!(
        within(data, used.saturating_sub(1)),
        Err(SyntaxError::LimitExceeded("bytes lexed per job"))
    );
}

/// The units the work bound is tested on: fake headers nested in unterminated strings, arrays
/// and dictionaries, bare `obj` and `trailer` keywords, streams with no `endstream`, values
/// that end before a fake header, closed strings, headers padded with long white-space runs,
/// values followed by a comment that runs to the end of the file's one line, fake headers in
/// comments, names that spell the keywords, and rejected keywords that begin with `obj` and
/// `trailer` (ADR 0040 rule 1: each is lexed once more by the header or trailer check).
const UNITS: [&[u8]; 17] = [
    b"9 0 obj (",
    b"9 0 obj <<",
    b"obj ",
    b"trailer ",
    b"9 0 obj << >> stream\n",
    b"9 0 obj 7 ",
    b"(x) ",
    b"9 0 obj [ 9 0 obj ",
    b"9 0 obj << /A 1 8 0 obj ",
    b"9                                                                0                                                                obj ",
    // A comment after a value, all on one line: the look-ahead steps over the rest of the line,
    // whose `obj`s are not searched again (R1.2).
    b"9 0 obj 7 %",
    b"9 0 obj << >> %",
    // A fake header in a comment, and names spelling the keywords (S1.4).
    b"% 9 0 obj 9 0 obj\n",
    b"/trailer /obj ",
    b"/9 0 obj ",
    b"9 0 obj [ 1 0 objXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX\n",
    b"9 0 obj [ trailerXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX\n",
];

/// The bound specs/core/rebuild.md (Limits, Work bound) states: bytes charged per byte of the
/// file, beyond the root's own.
const BOUND: usize = 9;

/// ADR 0021 point 4: the scan's work is linear in the file's size. Each unit repeated n, 2n and
/// 3n times adds exactly the same charge per n (no term grows with the count), and the whole
/// charge stays within [`BOUND`] bytes per byte of the file, plus the root's own bytes.
#[test]
fn the_scan_is_linear_on_hostile_shapes() {
    let root = charged(ROOT);
    for unit in UNITS {
        let c: Vec<usize> = [500, 1000, 1500]
            .iter()
            .map(|n| charged(&hostile(unit, *n)))
            .collect();
        let name = String::from_utf8_lossy(unit);
        assert_eq!(c[1] - c[0], c[2] - c[1], "{name}");
        let len = hostile(unit, 1500).len();
        assert!(
            c[2] <= BOUND * (len - ROOT.len()) + root,
            "{name}: {}",
            c[2]
        );
    }
    // Mixes after a stream with no `endstream` (its search charges the rest of the file once):
    // padded headers, each searched, looked back over and lexed; failed arrays whose header
    // bytes are lexed in the failed value, looked back over and lexed again (S2.3); integers
    // whose reference look-aheads read the tokens after them again; and rule 1's long keywords.
    for (unit, n) in [
        (UNITS[9], 300),
        (&b"9 0 obj [\n"[..], 2000),
        (&b"9 0 obj [1 2 R\n"[..], 2000),
        (&b"9 0 obj [1 2 3 4 5 6 7\n"[..], 2000),
        (UNITS[15], 300),
        (UNITS[16], 300),
    ] {
        let mut mix = ROOT.to_vec();
        mix.extend(b"9 0 obj << >> stream\n");
        for _ in 0..n {
            mix.extend(unit);
        }
        let c = charged(&mix);
        let name = String::from_utf8_lossy(unit);
        assert!(c <= BOUND * (mix.len() - ROOT.len()) + root, "{name}: {c}");
    }
}

/// Every `Ok` comes after a budget check of every byte charged (ADR 0021 point 4), mid-scan.
#[test]
fn the_scan_answers_within_the_budget() {
    for data in [ROOT.to_vec(), hostile(UNITS[4], 10), hostile(UNITS[0], 10)] {
        assert_exact_budget(&data);
    }
}

/// The smallest `max_objects_per_job` at which the scan answers `data`.
fn least_objects(data: &[u8]) -> usize {
    let at = |n| {
        let limits = Limits {
            max_objects_per_job: n,
            ..Limits::default()
        };
        scan_with(data, &limits).0.map(|_| ())
    };
    let least = (1..1000).find(|n| at(*n).is_ok()).unwrap_or(0);
    assert_eq!(
        at(least.saturating_sub(1)),
        Err(SyntaxError::LimitExceeded("objects per job"))
    );
    least
}

/// Every object the scan builds counts against `max_objects_per_job`, used or not: an
/// unused `[1 2 3]` adds its 4 objects, at the limit and one under.
#[test]
fn the_scan_counts_every_object_it_builds() {
    let mut more = ROOT.to_vec();
    more.extend(b"9 0 obj [1 2 3] endobj\n");
    assert_eq!(least_objects(&more), least_objects(ROOT) + 4);
}

/// The byte read before a header's number and before `trailer` is charged (S1.1): a header
/// one byte into the file charges 3 bytes more than at its first byte (the leading byte is
/// searched once, and read twice by the look-back: once where the number's digits stop, once
/// as the byte before the number; R2.5), and the budget check falls between the last of
/// those and one past it.
#[test]
fn the_reads_before_a_keyword_are_charged() {
    let at_start = ROOT.strip_prefix(b"%PDF-1.7\n").unwrap_or_default();
    let mut shifted = b" ".to_vec();
    shifted.extend(at_start);
    assert_eq!(charged(&shifted), charged(at_start) + 3);
    let mut trailer_start = b"trailer << /Root 1 0 R >>\n".to_vec();
    trailer_start.extend(at_start);
    let mut trailer_shifted = b" ".to_vec();
    trailer_shifted.extend(&trailer_start);
    // The extra byte is searched once and read once as the byte before `trailer`; the header
    // after it is unchanged.
    assert_eq!(charged(&trailer_shifted), charged(&trailer_start) + 2);
    for data in [shifted, trailer_shifted] {
        assert_exact_budget(&data);
    }
}

/// A stream's direct `/Length` is checked by reading at most 4 bytes of white space and 9 more
/// at its end (S1.3, S2.1): streams whose `/Length` points into one long white-space run, each
/// with its own early `endstream`, stay under the bound when both the stream count and the
/// run grow, and the charge grows by the same amount each time both double.
#[test]
fn stream_lengths_add_no_work() {
    let file = |streams: usize, run: usize| {
        let mut data = ROOT.to_vec();
        for _ in 0..streams {
            data.extend(
                format!("9 0 obj << /Length {run} >> stream\nx\nendstream endobj\n").as_bytes(),
            );
        }
        data.extend(vec![b' '; run]);
        data
    };
    let root = charged(ROOT);
    let mut c = Vec::new();
    for (streams, run) in [(100, 10_000), (200, 20_000), (300, 30_000)] {
        let data = file(streams, run);
        let used = charged(&data);
        assert!(
            used <= BOUND * (data.len() - ROOT.len()) + root,
            "{streams} {run}: {used}"
        );
        c.push(used);
    }
    assert_eq!(c[1] - c[0], c[2] - c[1]);
}

/// A direct `/Length` that misses `endstream` charges the white space it steps over (at most
/// 4 bytes) and the 9 bytes compared with `endstream` (R3.2), against the same file with the
/// unusable length `-1` (the same tokens): landing on 2 spaces and `zz` adds 11, landing on
/// `zz` adds 9; each file answers at exactly its charge and fails one byte under.
#[test]
fn a_missed_length_charges_its_check() {
    let file = |length: &str| {
        let mut data = ROOT.to_vec();
        data.extend(
            format!("9 0 obj << /Length {length} >> stream\nab  zz\nendstream endobj\n").as_bytes(),
        );
        data
    };
    let unusable = charged(&file("-1"));
    assert_eq!(charged(&file("02")), unusable + 2 + 9);
    assert_eq!(charged(&file("04")), unusable + 9);
    // A length that holds (S4.3): `ab` then 2 spaces and `endstream` charges those 2 and the 9
    // matched, where the unusable length's search charges `ab`, the spaces and the 9: 2 less.
    let held = |length: &str| {
        let mut data = ROOT.to_vec();
        data.extend(
            format!("9 0 obj << /Length {length} >> stream\nab  endstream endobj\n").as_bytes(),
        );
        data
    };
    assert_eq!(charged(&held("02")) + 2, charged(&held("-1")));
    for data in [file("02"), file("04"), file("-1"), held("02")] {
        assert_exact_budget(&data);
    }
}

/// #1032 (specs/core/rebuild.md, Limits): the rebuild draws on the budget the chain read spent,
/// bytes and objects, so a damaged file is bounded by one budget. Here the chain read lexes the
/// catalog at `startxref 0` (its integer starts no cross-reference stream) and fails; `parse`
/// answers the rebuilt view at exactly the chain read's charges plus the scan's, and one under
/// either is the limit. A rebuild on a fresh budget would answer one under.
#[test]
fn the_rebuild_keeps_the_chain_reads_charges() {
    let mut data = ROOT.to_vec();
    data.extend(b"trailer\n<< /Root 1 0 R >>\nstartxref\n9\n%%EOF\n");
    let (chain_bytes, chain_objects) = chain_charges(&data, &Limits::default());
    assert!(
        chain_bytes > 0 && chain_objects > 0,
        "{chain_bytes} {chain_objects}"
    );
    let scan_bytes = charged(&data);
    let parse = |limits: &Limits| {
        XrefDocument::parse(&data, limits, crate::nd()).map(|d| d.recovery().rebuild())
    };
    let bytes = |slack| Limits {
        lex_budget_factor: 0,
        lex_budget_slack: slack,
        ..Limits::default()
    };
    let rebuilt = Ok(Some(RebuildCause::NoSectionAtOffset));
    assert_eq!(parse(&bytes(chain_bytes + scan_bytes)), rebuilt);
    assert_eq!(
        parse(&bytes(chain_bytes + scan_bytes - 1)),
        Err(SyntaxError::LimitExceeded("bytes lexed per job"))
    );
    let objects = |n| Limits {
        max_objects_per_job: n,
        ..Limits::default()
    };
    let least = least_objects(&data) + chain_objects;
    assert_eq!(parse(&objects(least)), rebuilt);
    assert_eq!(
        parse(&objects(least - 1)),
        Err(SyntaxError::LimitExceeded("objects per job"))
    );
}

/// [`ROOT`] with a table listing objects 1 to 3, object 1's entry at object 2's header when
/// `missed` (so it doesn't hold its object), and `/Root 1 0 R`.
fn root_listed(missed: bool) -> Vec<u8> {
    let at = |n: &[u8]| ROOT.windows(n.len()).position(|w| w == n).unwrap_or(0);
    let (one, two, three) = (at(b"1 0 obj"), at(b"2 0 obj"), at(b"3 0 obj"));
    let one = if missed { two } else { one };
    let mut data = ROOT.to_vec();
    let table = data.len();
    data.extend(b"xref\n0 4\n0000000000 65535 f\r\n");
    for o in [one, two, three] {
        data.extend(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    data.extend(
        format!("trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n").as_bytes(),
    );
    data
}

const CATALOG_REF: ObjRef = ObjRef {
    num: 1,
    generation: 0,
};

/// The used-entry rebuild (specs/core/rebuild.md item 1, Limits) draws on what the chain read
/// and the reads before it spent: at exactly those bytes plus the scan's it answers the rebuilt
/// view, one less is the limit; and the same for the objects built before it plus the least
/// the scan needs.
#[test]
fn the_used_entry_rebuild_keeps_what_was_spent() {
    let data = root_listed(true);
    let run = |limits: &Limits| {
        let doc = XrefDocument::parse(&data, limits, crate::nd())?;
        let missed = doc.resolve(CATALOG_REF).map(|_| ());
        assert_eq!(
            missed,
            Err(SyntaxError::Malformed {
                what: "object header does not match xref",
                offset: ROOT.windows(7).position(|w| w == b"2 0 obj").unwrap_or(0),
            })
        );
        let spent = (doc.read_state().0, doc.objects_built());
        let rebuilt = doc.rebuild_used_entry()?;
        Ok::<_, SyntaxError>((spent, rebuilt.and_then(|d| d.recovery().rebuild())))
    };
    let ((bytes, objects), cause) = run(&Limits::default()).expect("rebuilds");
    assert_eq!(cause, Some(RebuildCause::UsedEntry));
    assert!(bytes > 0 && objects > 0, "{bytes} {objects}");
    let scan_bytes = charged(&data);
    let slack = |slack| Limits {
        lex_budget_factor: 0,
        lex_budget_slack: slack,
        ..Limits::default()
    };
    let rebuilt = |r: Result<_, _>| r.map(|(_, cause)| cause);
    assert_eq!(
        rebuilt(run(&slack(bytes + scan_bytes))),
        Ok(Some(RebuildCause::UsedEntry))
    );
    assert_eq!(
        rebuilt(run(&slack(bytes + scan_bytes - 1))),
        Err(SyntaxError::LimitExceeded("bytes lexed per job"))
    );
    let max_objects = |n| Limits {
        max_objects_per_job: n,
        ..Limits::default()
    };
    let least = least_objects(&data) + objects;
    assert_eq!(
        rebuilt(run(&max_objects(least))),
        Ok(Some(RebuildCause::UsedEntry))
    );
    assert_eq!(
        rebuilt(run(&max_objects(least - 1))),
        Err(SyntaxError::LimitExceeded("objects per job"))
    );
}

/// The used-entry rebuild runs only on a view that missed an entry: one with no miss is
/// returned as it is (a rebuilt one with a miss: `xref::tests::a_rebuilt_view_is_never_rebuilt`);
/// and a report read's miss is never kept, while an earlier miss stays.
#[test]
fn the_used_entry_rebuild_runs_once_and_only_after_a_miss() {
    let limits = Limits::default();
    let intact = root_listed(false);
    let doc = XrefDocument::parse(&intact, &limits, crate::nd()).expect("parses");
    assert!(doc.resolve(CATALOG_REF).is_ok());
    assert!(!doc.missed_entry());
    let same = doc.rebuild_used_entry().expect("as it is").expect("a view");
    assert_eq!(same.recovery().rebuild(), None);
    // A report read's miss is not kept; after a used read's miss, a report read keeps it.
    let missed = root_listed(true);
    let doc = XrefDocument::parse(&missed, &limits, crate::nd()).expect("parses");
    assert!(doc.resolve_for_report(CATALOG_REF).is_err());
    assert!(!doc.missed_entry());
    assert!(doc.resolve(CATALOG_REF).is_err());
    assert!(doc.missed_entry());
    assert!(doc.resolve_for_report(CATALOG_REF).is_err());
    assert!(doc.missed_entry());
    let rebuilt = doc.rebuild_used_entry().expect("rebuilds").expect("a root");
    assert_eq!(rebuilt.recovery().rebuild(), Some(RebuildCause::UsedEntry));
}

/// A scan's answer and its counts: the outcome, the bytes charged and the objects built.
type Counted = (Result<Outcome, SyntaxError>, usize, usize);

/// How a starved run is fed at each `NeedData`: every chunk it names, or only the first.
#[derive(Debug, Clone, Copy)]
enum Feed {
    Named,
    First,
}

/// The scan of `data` in an operation (ADR 0045 point 3) over a store holding the chunks in
/// `held`, with the state it ran over.
fn scan_held(data: &[u8], held: &[usize], limits: &Limits) -> (Counted, FileBytes, DocState) {
    let mut bytes = FileBytes::new(data.len() as u64, limits).expect("store");
    for &i in held {
        let span = bytes.chunk_span(i).expect("chunk");
        bytes.supply(i, &data[span]).expect("supplied");
    }
    let budget = LexBudget::new(data.len(), limits);
    let state = DocState::new(budget, BTreeMap::new(), Some(Operation::new(1)));
    ScanState::start(&state, limits);
    let out = scan((&bytes).into(), limits, &state).map(|r| r.map(outcome_of));
    let counted = (out, state.budget().used(), state.budget().objects());
    (counted, bytes, state)
}

/// The scan of `data` starved: it starts with no chunk held, and at each `NeedData` the state
/// is restored to its last commit point (ADR 0045 point 4), `feed` chunks are supplied and the
/// scan runs again from its continuation. Also returns every set of chunks asked for. Each ask
/// names at least one chunk and none held (point 9), and the scan ends within as many asks as
/// the file has chunks; once it answers anything else, its continuation is gone. After each
/// restore the continuation's position and the bytes charged never go back, and the store is
/// rebuilt without the chunks wholly before the byte ahead of the continuation's floor: no later
/// ask names one, so a rerun goes on from its last commit point and never reads a finished value
/// again (a scan that starts over asks for chunk 0 again).
fn scan_starved(data: &[u8], feed: Feed, limits: &Limits) -> (Counted, Vec<Vec<usize>>) {
    let mut bytes = FileBytes::new(data.len() as u64, limits).expect("store");
    let budget = LexBudget::new(data.len(), limits);
    let state = DocState::new(budget, BTreeMap::new(), Some(Operation::new(1)));
    ScanState::start(&state, limits);
    let mut asks = Vec::new();
    let mut last = (0, 0);
    let mut low = 0;
    loop {
        let out = scan((&bytes).into(), limits, &state).map(|r| r.map(outcome_of));
        let Err(SyntaxError::NeedData(set)) = out else {
            assert!(
                state.scan_state().is_none(),
                "the continuation outlived the scan"
            );
            let counted = (out, state.budget().used(), state.budget().objects());
            return (counted, asks);
        };
        let named = set.as_slice().to_vec();
        assert!(!named.is_empty() && named.iter().all(|&i| !bytes.is_held(i)));
        assert!(
            named.iter().all(|&i| i >= low),
            "asked below the floor: {named:?} {low}"
        );
        state.restore().expect("restored");
        let (at, floor) = {
            let slot = state.scan_state();
            let st = slot.as_ref().expect("a continuation");
            (st.position().0, st.floor())
        };
        let now = (at, state.budget().used());
        assert!(
            now.0 >= last.0 && now.1 >= last.1,
            "went back: {last:?} to {now:?}"
        );
        last = now;
        low = low.max(floor.saturating_sub(1) / CHUNK);
        let mut kept = FileBytes::new(data.len() as u64, limits).expect("store");
        for i in (low..bytes.chunk_count()).filter(|&i| bytes.is_held(i)) {
            let span = kept.chunk_span(i).expect("chunk");
            kept.supply(i, &data[span]).expect("supplied");
        }
        bytes = kept;
        let fed = match feed {
            Feed::Named => &named[..],
            Feed::First => &named[..1],
        };
        for &i in fed {
            let span = bytes.chunk_span(i).expect("chunk");
            bytes.supply(i, &data[span]).expect("supplied");
        }
        asks.push(named);
        assert!(asks.len() <= bytes.chunk_count(), "more asks than chunks");
    }
}

/// A file whose values cross chunk boundaries: a string over three chunks, then a value that
/// fails (`>>` where an array element belongs) after a string over two.
fn values_over_chunks() -> Vec<u8> {
    let long = "a".repeat(150_000);
    let failing = "b".repeat(70_000);
    format!(
        "%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n9 0 obj ({long}) endobj\n\
         8 0 obj [ ({failing}) >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> \
         endobj\n3 0 obj << /Type /Page /Parent 2 0 R >> endobj\ntrailer << /Root 1 0 R >>\n"
    )
    .into_bytes()
}

/// A comment line past a batch end (ADR 0052 Requirements on future callers point 1), holding
/// a header and a trailer just after it that the scan must not read.
fn long_comment() -> Vec<u8> {
    let mut data = b"%PDF-1.7\n%".to_vec();
    data.resize(BATCH_BYTES + 100, b'x');
    data.extend(b" 7 0 obj << /Type /Catalog >> endobj trailer << /Root 7 0 R >> ");
    data.resize(BATCH_BYTES + 200_000, b'x');
    data.extend(b"\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n");
    data
}

/// Junk past a batch end with no keyword in it, then a header whose `obj` starts two bytes
/// before the next batch end and ends after it.
fn junk() -> Vec<u8> {
    let mut data = b"1 0 obj << /Type /Catalog >> endobj\n".to_vec();
    data.resize(2 * BATCH_BYTES - 7, b'z');
    data.extend(b"\n4 0 obj (x) endobj\n");
    assert_eq!(find(&data, b"4 0 obj"), Some(2 * BATCH_BYTES - 6));
    data.extend(b"trailer << /Root 1 0 R >>\n");
    data
}

/// A comment whose line ends exactly at a batch end: the search stops there inside the
/// comment, and the next one finds the line's end at its first byte.
fn comment_to_batch_end() -> Vec<u8> {
    let mut data = b"%PDF-1.7\n% 5 0 obj".to_vec();
    data.resize(BATCH_BYTES, b'x');
    data.extend(b"\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n");
    data
}

fn find(data: &[u8], needle: &[u8]) -> Option<usize> {
    data.windows(needle.len()).position(|w| w == needle)
}

/// ADR 0045 point 7 for the scan: a starved scan, stopped between committed values, in the
/// middle of a value (`Feed::First` stops inside every value over a chunk boundary), inside a
/// comment line over a batch end and inside junk over one, answers what the scan with every
/// chunk held answers, with the same bytes charged and objects built: each piece of work is
/// charged once, so a rerun neither starts over nor skips what its last commit point didn't
/// keep.
#[test]
fn a_starved_scan_answers_as_the_whole_scan() {
    let cases = [
        ("values-over-chunks", values_over_chunks()),
        ("long-comment", long_comment()),
        ("junk", junk()),
        ("comment-to-batch-end", comment_to_batch_end()),
        ("encrypt-null-after", encrypted_early(true)),
    ];
    let limits = Limits::default();
    for (name, data) in cases {
        let every: Vec<usize> = (0..data.len().div_ceil(CHUNK)).collect();
        let (whole, ..) = scan_held(&data, &every, &limits);
        assert!(matches!(whole.0, Ok(Some(_))), "{name}: {:?}", whole.0);
        for feed in [Feed::Named, Feed::First] {
            let (starved, asks) = scan_starved(&data, feed, &limits);
            assert_eq!(starved, whole, "{name} {feed:?}");
            // Fed one chunk at a time, the scan stops once per chunk.
            let least = match feed {
                Feed::Named => 1,
                Feed::First => data.len().div_ceil(CHUNK),
            };
            assert!(asks.len() >= least, "{name} {feed:?}: {asks:?}");
        }
    }
    let root = |data: &[u8]| outcome(data).map(|o| o.map(|(_, (num, _), _)| num));
    assert_eq!(root(&long_comment()), Ok(Some(1)));
    assert_eq!(root(&comment_to_batch_end()), Ok(Some(1)));
    let nums = |data: &[u8]| {
        outcome(data).map(|o| o.map(|(e, ..)| e.iter().map(|e| e.0).collect::<Vec<_>>()))
    };
    assert_eq!(nums(&long_comment()), Ok(Some(vec![1])));
    assert_eq!(nums(&junk()), Ok(Some(vec![1, 4])));
    let kinds = outcome(&encrypted_early(true)).map(|o| o.map(|(.., t)| t));
    assert_eq!(
        kinds,
        Ok(Some(Tolerances::of(&[Tolerance::EncryptNullOverOlder])))
    );
}

/// `n` bytes of `fill` after `head`, then a catalog and a trailer.
fn filled(head: &[u8], fill: u8, n: usize) -> Vec<u8> {
    let mut data = head.to_vec();
    data.resize(n, fill);
    data.extend(b"\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n");
    data
}

/// The commit points inside skipped bytes (ADR 0052 Requirements on future callers point 1):
/// with the first one or two batches' chunks held, a scan inside a comment line, or inside
/// junk, stops at the next chunk with its continuation at that batch end, the comment flag
/// kept, and asks for the chunks forward from there. A run that stops at its first read leaves
/// the continuation the decision started.
#[test]
fn skipped_bytes_commit_at_each_batch_end() {
    let per = BATCH_BYTES / CHUNK;
    let comment = filled(b"%PDF-1.7\n%", b'x', 2 * BATCH_BYTES + 100_000);
    let junk = filled(b"", b'z', 2 * BATCH_BYTES + 100_000);
    for batches in [1, 2] {
        let held: Vec<usize> = (0..batches * per).collect();
        for (data, in_comment) in [(&comment, true), (&junk, false)] {
            let ((out, ..), _, state) = scan_held(data, &held, &Limits::default());
            let Err(SyntaxError::NeedData(set)) = out else {
                panic!("a NeedData: {out:?}");
            };
            let count = data.len().div_ceil(CHUNK);
            let want: Vec<usize> = (batches * per..((batches + 1) * per).min(count)).collect();
            assert_eq!(set.as_slice(), &want[..], "{batches} {in_comment}");
            state.restore().expect("restored");
            let at = state.scan_state().as_ref().map(|s| s.position());
            assert_eq!(at, Some((batches * BATCH_BYTES, in_comment)));
            assert_eq!(state.budget().used(), batches * BATCH_BYTES);
        }
    }
    let ((out, ..), _, state) = scan_held(&junk, &[], &Limits::default());
    assert!(matches!(out, Err(SyntaxError::NeedData(_))), "{out:?}");
    state.restore().expect("restored");
    let at = state.scan_state().as_ref().map(|s| s.position());
    assert_eq!((at, state.budget().used()), (Some((0, false)), 0));
    // A state with no continuation started has no scan in progress: it reads nothing and finds
    // nothing, so the rebuild's own start (`rebuilt_by_scan`) is what every rebuild test runs.
    let limits = Limits::default();
    let state = DocState::new(LexBudget::new(16, &limits), BTreeMap::new(), None);
    let bytes = FileBytes::new(16, &limits).expect("store");
    let out = scan((&bytes).into(), &limits, &state).map(|r| r.is_some());
    assert_eq!((out, state.budget().used()), (Ok(false), 0));
    // With every chunk held the scan ends and drops its continuation.
    let data = long_comment();
    let every: Vec<usize> = (0..data.len().div_ceil(CHUNK)).collect();
    let (_, _, state) = scan_held(&data, &every, &Limits::default());
    assert!(state.scan_state().is_none());
}

/// A gauge that refuses its `refuse`-th read (counted from 0) and no other.
struct RefuseOne {
    reads: AtomicUsize,
    refuse: AtomicUsize,
}

impl Gauge for RefuseOne {
    fn counted(&self) -> usize {
        if self.reads.fetch_add(1, SeqCst) == self.refuse.load(SeqCst) {
            usize::MAX
        } else {
            0
        }
    }

    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN.saturating_add(usize::MAX / 2)
    }
}

/// A charge the scan's `NeedData` path makes, refused, is final: every gauge read of a run that
/// stops at its first chunk is refused in turn, the last ones being the batch's own reservation
/// (`FileBytes::forward`), and each answers `LimitExceeded("memory")` with no continuation left
/// (specs/core/rebuild.md item 7, The end).
#[test]
fn a_refused_batch_is_final() {
    let gauge: &'static RefuseOne = Box::leak(Box::new(RefuseOne {
        reads: AtomicUsize::new(0),
        refuse: AtomicUsize::new(usize::MAX),
    }));
    crate::mem::meter()
        .install(gauge)
        .expect("one gauge per test thread");
    let data = junk();
    let limits = Limits::default();
    let run = |refuse: usize| {
        let bytes = FileBytes::new(data.len() as u64, &limits).expect("store");
        let budget = LexBudget::new(data.len(), &limits);
        let state = DocState::new(budget, BTreeMap::new(), Some(Operation::new(1)));
        ScanState::start(&state, &limits);
        gauge.reads.store(0, SeqCst);
        gauge.refuse.store(refuse, SeqCst);
        let out = scan((&bytes).into(), &limits, &state).map(|r| r.is_some());
        gauge.refuse.store(usize::MAX, SeqCst);
        (out, gauge.reads.load(SeqCst), state.scan_state().is_some())
    };
    let (out, reads, kept) = run(usize::MAX);
    let Err(SyntaxError::NeedData(set)) = out else {
        panic!("a NeedData: {out:?}");
    };
    assert_eq!(set.as_slice().len(), 16);
    assert!(kept && reads > 1, "{reads}");
    for k in 0..reads {
        let (out, ..) = run(k);
        let left = run(k).2;
        assert_eq!(
            out,
            Err(SyntaxError::LimitExceeded("memory")),
            "read {k} of {reads}"
        );
        assert!(!left, "read {k} of {reads}: the continuation was left");
    }
}

/// A trailer with an `/Encrypt` value in chunk 0, then a catalog three chunks on; with
/// `null_after`, a newer trailer whose `/Encrypt` is null and whose `/Root` is a reference.
fn encrypted_early(null_after: bool) -> Vec<u8> {
    let mut data = b"trailer << /Root 1 0 R /Encrypt 5 0 R >>\n".to_vec();
    data.resize(3 * CHUNK, b' ');
    data.extend(b"1 0 obj << /Type /Catalog >> endobj\n");
    if null_after {
        data.extend(b"trailer << /Root 1 0 R /Encrypt null >>\n");
    }
    data
}

/// A trailer with an `/Encrypt` value one batch end past the file's start.
fn encrypted_past_a_batch_end() -> Vec<u8> {
    let mut data = b"1 0 obj << /Type /Catalog >> endobj\n".to_vec();
    data.resize(BATCH_BYTES + 5_000, b' ');
    data.extend(b"trailer << /Root 1 0 R /Encrypt 5 0 R >>\n");
    data
}

/// A starved scan that ends in an error ends in the same one, with the same bytes charged and
/// objects built, as the scan with every chunk held (ADR 0045 point 7): the lexing budget spent
/// in junk past a batch end (a later segment than the commit point there), and in the middle of
/// a value; the entry cap met by a definition read across chunks; and the refusal of a trailer
/// `/Encrypt` value read after a batch end. Each error drops the continuation
/// (`scan_starved`).
#[test]
fn a_starved_scan_fails_as_the_whole_scan() {
    let budget = |slack| Limits {
        lex_budget_factor: 0,
        lex_budget_slack: slack,
        ..Limits::default()
    };
    let entries = Limits {
        max_xref_entries: 2,
        ..Limits::default()
    };
    let cases = [
        ("budget-in-junk", junk(), budget(BATCH_BYTES + 70_000)),
        ("budget-in-value", values_over_chunks(), budget(100_000)),
        ("entries", values_over_chunks(), entries),
        ("encrypt", encrypted_past_a_batch_end(), Limits::default()),
        ("encrypt-early", encrypted_early(false), Limits::default()),
    ];
    let want = [
        SyntaxError::LimitExceeded("bytes lexed per job"),
        SyntaxError::LimitExceeded("bytes lexed per job"),
        SyntaxError::LimitExceeded("cross-reference entries"),
        SyntaxError::Unsupported("encrypted documents"),
        SyntaxError::Unsupported("encrypted documents"),
    ];
    for ((name, data, limits), want) in cases.into_iter().zip(want) {
        let every: Vec<usize> = (0..data.len().div_ceil(CHUNK)).collect();
        let (whole, ..) = scan_held(&data, &every, &limits);
        assert_eq!(whole.0, Err(want), "{name}: the whole scan");
        for feed in [Feed::Named, Feed::First] {
            let (starved, asks) = scan_starved(&data, feed, &limits);
            assert_eq!(starved, whole, "{name} {feed:?}");
            assert!(!asks.is_empty(), "{name} {feed:?}");
        }
    }
}
