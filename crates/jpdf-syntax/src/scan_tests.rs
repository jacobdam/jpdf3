//! The rebuild scan, called directly (ADR 0021 point 4, ADR 0040; specs/core/rebuild.md): where
//! the search resumes after a failed value, the root and encryption rules, the limits and the
//! work bound. #1032 opens the same inputs through the chain read and the engine.

use crate::lexer::LexBudget;
use crate::scan::scan;
use crate::{Limits, Object, SyntaxError, Tolerance, Tolerances};

/// What a scan answers, compared whole: the kept definitions as `(number, offset, generation)`,
/// the root `(number, generation)` and the tolerances; `None` when no root was found.
type Outcome = Option<(Vec<(u32, u32, u16)>, (u32, u16), Tolerances)>;

fn scan_with(data: &[u8], limits: &Limits) -> (Result<Outcome, SyntaxError>, usize) {
    let budget = LexBudget::new(data.len(), limits);
    let out = scan(data, limits, &budget).map(|r| {
        r.map(|r| {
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
        })
    });
    (out, budget.used())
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

/// Rule 6, the refusal after an earlier stream with no `endstream` (specs/core/rebuild.md item
/// 4): the later stream is refused at the byte after its `stream`, where the trailer starts; a
/// scan that jumped past the rest of the file after the refusal would open it as plain. Its
/// near miss without `/Encrypt` takes the trailer's root.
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

/// specs/core/rebuild.md item 5's root rules (ADR 0021 point 4), each against its near miss.
#[test]
fn the_root_is_chosen_by_item_5() {
    let page: &[u8] = b"%PDF-1.7\n3 0 obj << /Type /Page >> endobj\n";
    let untyped: &[u8] = b"4 0 obj << /Pages 2 0 R >> endobj\n";
    let typed: &[u8] = b"6 0 obj << /Type /Other /Pages 2 0 R >> endobj\n";
    let cases: [(&str, Vec<u8>, Option<u32>); 9] = [
        // 1. The newest trailer whose `/Root` names a catalog or a `/Pages` dictionary.
        ("trailer", cat(&[TWO, PLAIN]), Some(5)),
        (
            "newest trailer",
            cat(&[TWO, PLAIN, b"trailer << /Root 1 0 R >>\n"]),
            Some(1),
        ),
        (
            "older trailer",
            cat(&[TWO, b"trailer << /Root 1 0 R >>\n", PLAIN]),
            Some(5),
        ),
        // A `/Root` naming a page is passed over; a dangling one too.
        (
            "page root",
            cat(&[page, b"trailer << /Root 3 0 R >>\n", untyped]),
            Some(4),
        ),
        (
            "dangling root",
            cat(&[page, b"trailer << /Root 7 0 R >>\n"]),
            None,
        ),
        // 2. The last catalog, only as the kept definition of its number.
        ("catalog", TWO.to_vec(), Some(1)),
        ("replaced", cat(&[TWO, b"1 0 obj 7 endobj\n"]), Some(5)),
        // 3. The last untyped `/Pages` dictionary; one with another `/Type` is none.
        ("untyped", cat(&[page, untyped]), Some(4)),
        ("typed", cat(&[page, typed]), None),
    ];
    for (name, data, want) in cases {
        assert_eq!(root(&data), Ok(want), "{name}");
    }
}

/// specs/core/rebuild.md item 5's encryption rules (ADR 0022 point 5 over the scan's trailers):
/// a refusal against its near miss, the newest lone null, and `/XRef` streams.
#[test]
fn the_encryption_of_item_5() {
    let older = b"trailer << /Root 5 0 R /Encrypt 9 0 R >>\n";
    let null = b"trailer << /Root 5 0 R /Encrypt null >>\n";
    let xref = b"7 0 obj << /Type /XRef /Encrypt 9 0 R >> stream\nx\nendstream endobj\n";
    let other = b"7 0 obj << /Type /Other /Encrypt 9 0 R >> stream\nx\nendstream endobj\n";
    let cut = b"7 0 obj << /Type /XRef /Encrypt 9 0 R >> stream\nx\n";
    let over = Tolerances::of(&[Tolerance::EncryptNullOverOlder]);
    let tol = |data: &[u8]| outcome(data).map(|o| o.map(|(_, _, t)| t));
    let cases: [(&str, Vec<u8>, Result<Option<Tolerances>, SyntaxError>); 9] = [
        ("value", cat(&[TWO, older]), Err(ENCRYPTED_ERR)),
        ("null", cat(&[TWO, null]), Ok(Some(Tolerances::NONE))),
        ("null over older", cat(&[TWO, older, null]), Ok(Some(over))),
        ("older null", cat(&[TWO, null, older]), Err(ENCRYPTED_ERR)),
        (
            "null twice",
            cat(&[
                TWO,
                older,
                b"trailer << /Root 5 0 R /Encrypt null /Encrypt null >>\n",
            ]),
            Err(ENCRYPTED_ERR),
        ),
        (
            "two roots",
            cat(&[
                TWO,
                older,
                b"trailer << /Root 5 0 R /Root 5 0 R /Encrypt null >>\n",
            ]),
            Err(ENCRYPTED_ERR),
        ),
        ("xref stream", cat(&[TWO, xref]), Err(ENCRYPTED_ERR)),
        ("xref stream cut", cat(&[TWO, cut]), Err(ENCRYPTED_ERR)),
        (
            "other stream",
            cat(&[TWO, other]),
            Ok(Some(Tolerances::NONE)),
        ),
    ];
    for (name, data, want) in cases {
        assert_eq!(tol(&data), want, "{name}");
    }
}

/// Item 2's header and trailer finding: in a comment or after `/` none is found, right after
/// the comment's line or a name one is; 33 white-space bytes and 10 digits are read, 11 not;
/// item 4: a forged `endstream` and trailer in stream data whose direct length ends at the real
/// `endstream` after at most 4 bytes of white space are skipped, after 5 the trailer is read.
#[test]
fn headers_and_trailers_are_found_by_items_2_and_4() {
    let pad = " ".repeat(33);
    let padded = format!("1{pad}0{pad}obj << /Type /Catalog >> endobj\n");
    let digits = |n: usize| format!("{}1 0 obj << /Type /Catalog >> endobj\n", "0".repeat(n - 1));
    let forged = |gap: usize| {
        let data = format!("x\nendstream\ntrailer << /Root 1 0 R >>{}", " ".repeat(gap));
        format!(
            "7 0 obj << /Length {} >> stream\n{data}endstream endobj\n",
            data.len() - gap
        )
    };
    let cases: [(&str, Vec<u8>, Option<u32>); 10] = [
        (
            "comment",
            cat(&[TWO, b"% 1 0 obj << /Type /Catalog >>\n", PLAIN]),
            Some(5),
        ),
        (
            "comment trailer",
            cat(&[TWO, b"% trailer << /Root 1 0 R >>\n", PLAIN]),
            Some(5),
        ),
        (
            "after comment",
            cat(&[TWO, PLAIN, b"%\ntrailer << /Root 1 0 R >>\n"]),
            Some(1),
        ),
        (
            "name",
            cat(&[TWO, PLAIN, b"/trailer << /Root 1 0 R >>\n"]),
            Some(5),
        ),
        (
            "after name",
            cat(&[TWO, PLAIN, b"/x trailer << /Root 1 0 R >>\n"]),
            Some(1),
        ),
        ("padded", cat(&[b"%PDF-1.7\n", padded.as_bytes()]), Some(1)),
        (
            "10 digits",
            cat(&[b"%PDF-1.7\n", digits(10).as_bytes()]),
            Some(1),
        ),
        (
            "11 digits",
            cat(&[b"%PDF-1.7\n", digits(11).as_bytes()]),
            None,
        ),
        (
            "length 4",
            cat(&[TWO, PLAIN, forged(4).as_bytes()]),
            Some(5),
        ),
        (
            "length 5",
            cat(&[TWO, PLAIN, forged(5).as_bytes()]),
            Some(1),
        ),
    ];
    for (name, data, want) in cases {
        assert_eq!(root(&data), Ok(want), "{name}");
    }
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
        within(data, used - 1),
        Err(SyntaxError::LimitExceeded("bytes lexed per document"))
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

/// The smallest `max_objects_per_document` at which the scan answers `data`.
fn least_objects(data: &[u8]) -> usize {
    let at = |n| {
        let limits = Limits {
            max_objects_per_document: n,
            ..Limits::default()
        };
        scan_with(data, &limits).0.map(|_| ())
    };
    let least = (1..1000).find(|n| at(*n).is_ok()).unwrap_or(0);
    assert_eq!(
        at(least.saturating_sub(1)),
        Err(SyntaxError::LimitExceeded("objects per document"))
    );
    least
}

/// Every object the scan builds counts against `max_objects_per_document`, used or not: an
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
