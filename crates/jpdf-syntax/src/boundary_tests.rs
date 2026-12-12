//! Tests that kill cargo-mutants survivors of the lexer, parser and cross-reference reader
//! (#87, audit 0001): exact limit boundaries, delimiter and digit classes, and error text. They
//! sit in their own module so they go through the same crate-internal entry points
//! (`Parser`, `XrefDocument`) as the code under test.

use crate::lexer::{LexBudget, Parser, Token};
use crate::xref::chain_only;
use crate::{Limits, ObjRef, Object, SyntaxError, XrefDocument};

/// The expected error, built here rather than through the crate's own `malformed` helper, so
/// a change in what that helper reports fails these tests.
fn err(what: &'static str, offset: usize) -> SyntaxError {
    SyntaxError::Malformed { what, offset }
}

fn parse_with(src: &[u8], limits: &Limits) -> Result<Object, SyntaxError> {
    let budget = LexBudget::new(src.len(), limits);
    Parser::new(src, 0, limits, &budget)
        .parse_object()
        .map_err(SyntaxError::from)
}

fn parse(src: &[u8]) -> Result<Object, SyntaxError> {
    parse_with(src, &Limits::default())
}

/// `SyntaxError`'s own text. The CLI prints the `EngineError` it becomes (ops/judge/CONTRACT.md
/// §1). The conversion is checked only for the cases that `Document::open` meets in the engine
/// tests (crates/jpdf-engine/tests/open.rs and boundaries.rs: among them the empty file and the
/// xref entry limit), and tools/jpdf-cli/tests/messages.rs checks one full stderr line (an
/// empty file).
#[test]
fn display_text_of_every_variant() {
    let cases = [
        (err("bad", 9), "malformed PDF: bad at byte 9"),
        (
            SyntaxError::LimitExceeded("nesting depth"),
            "limit exceeded: nesting depth",
        ),
        (
            SyntaxError::Unsupported("encrypted documents"),
            "not implemented: encrypted documents",
        ),
    ];
    for (e, text) in cases {
        assert_eq!(e.to_string(), text, "{e:?}");
    }
}

#[test]
fn as_integer_reads_only_integers() {
    assert_eq!(Object::Integer(-4).as_integer(), Some(-4));
    for other in [
        Object::Real(4.0),
        Object::Null,
        Object::Ref(ObjRef {
            num: 4,
            generation: 0,
        }),
    ] {
        assert_eq!(other.as_integer(), None, "{other:?}");
    }
}

/// `max_objects_per_job` at its exact boundary, across parses: 3 + 2 objects reach a
/// limit of 5; one more object is refused.
#[test]
fn objects_per_document_limit_is_exact() {
    let limits = Limits {
        max_objects_per_job: 5,
        ..Limits::default()
    };
    let budget = LexBudget::new(16, &limits);
    let next = |src: &[u8]| {
        Parser::new(src, 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from)
    };
    assert!(next(b"[1 2]").is_ok());
    assert_eq!(next(b"[3]"), Ok(Object::Array(vec![Object::Integer(3)])));
    assert_eq!(
        next(b"4"),
        Err(SyntaxError::LimitExceeded("objects per job"))
    );
}

/// The lexing budget at its exact boundary inside one token: a run of regular characters is
/// checked after each byte, so `1234` parses with a budget of exactly 4 bytes and fails with 3.
#[test]
fn lex_budget_is_exact() {
    let lex = |slack| {
        let limits = Limits {
            lex_budget_factor: 0,
            lex_budget_slack: slack,
            ..Limits::default()
        };
        parse_with(b"1234", &limits)
    };
    assert_eq!(lex(4), Ok(Object::Integer(1234)));
    assert_eq!(
        lex(3),
        Err(SyntaxError::LimitExceeded("bytes lexed per job"))
    );
}

/// A string's closing `)` is charged after the string's last in-loop check, so the token
/// itself is checked once more before it is returned (#556; before, it parsed with a budget
/// of 3 and failed only at the next token read): `(xx)` fits a budget of exactly 4 bytes, and
/// the end of input after it too; 3 bytes fail at the string.
#[test]
fn lex_budget_is_checked_after_each_token() {
    let src = b"(xx)";
    let lex = |slack| {
        let limits = Limits {
            lex_budget_factor: 0,
            lex_budget_slack: slack,
            ..Limits::default()
        };
        let budget = LexBudget::new(src.len(), &limits);
        let mut p = Parser::new(src, 0, &limits, &budget);
        let first = p.parse_object().map_err(SyntaxError::from);
        let end = first.is_ok().then(|| {
            p.lexer
                .next_token()
                .map_err(SyntaxError::from)
                .map(|t| t.is_none())
        });
        (first, end)
    };
    assert_eq!(lex(4), (Ok(Object::String(b"xx".to_vec())), Some(Ok(true))));
    assert_eq!(
        lex(3),
        (Err(SyntaxError::LimitExceeded("bytes lexed per job")), None)
    );
}

/// Bytes lexed by a parse of `src` with the default limits, and its result.
fn lexed(src: &[u8]) -> (Result<Object, SyntaxError>, usize) {
    let limits = Limits::default();
    let budget = LexBudget::new(src.len(), &limits);
    let r = Parser::new(src, 0, &limits, &budget)
        .parse_object()
        .map_err(SyntaxError::from);
    (r, budget.used())
}

/// #556: every token kind whose last byte was charged after its last check (`[`, `]`, `<<`,
/// `>>`, a name's last byte or `#xx`, a string's `)` or `>`, the whitespace the reference
/// look-ahead steps over and rewinds) is checked before it is answered. Each source parses with
/// a budget of exactly the bytes it lexes (pinned here) and fails with one byte less.
#[test]
fn lex_budget_is_exact_for_every_token_kind() {
    // `source:bytes lexed`, with `_` for a space.
    let cases =
        "[]:2 <<>>:4 /A#41:5 /AB:3 (x):3 <41>:4 <4>:3 [1]:3 7_:2 7_0_:4 7_0_R:5 <</K_[]>>:9";
    for case in cases.split(' ') {
        let (text, n) = case.rsplit_once(':').expect("case has a count");
        let src = text.replace('_', " ");
        let src = src.as_bytes();
        let n: usize = n.parse().expect("count");
        let (want, used) = lexed(src);
        assert!(want.is_ok(), "{text}: {want:?}");
        assert_eq!(used, n, "{text}: bytes lexed");
        let at = |slack| {
            let limits = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: slack,
                ..Limits::default()
            };
            parse_with(src, &limits)
        };
        assert_eq!(at(n), want, "{text}: at the budget");
        assert_eq!(
            at(n.saturating_sub(1)),
            Err(SyntaxError::LimitExceeded("bytes lexed per job")),
            "{text}: one byte under"
        );
    }
}

/// #556 S1.1: an opening delimiter alone (`[`, `<<`) is a token the parser would only reject
/// later, so `next_token` is tested directly: the token at a budget of its bytes, the budget's
/// error one byte under.
#[test]
fn opening_delimiter_tokens_are_checked() {
    // `<< /K 1 >>` too: the first token is checked when more input follows (S2.2).
    for (src, n, want) in [
        (&b"["[..], 1, Token::ArrayStart),
        (b"<<", 2, Token::DictStart),
        (b"<< /K 1 >>", 2, Token::DictStart),
        (b"<</K 1>>", 2, Token::DictStart),
        (b"<<%c\n/K 1>>", 2, Token::DictStart),
    ] {
        let at = |slack| {
            let limits = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: slack,
                ..Limits::default()
            };
            let budget = LexBudget::new(src.len(), &limits);
            Parser::new(src, 0, &limits, &budget)
                .lexer
                .next_token()
                .map_err(SyntaxError::from)
        };
        assert_eq!(at(n), Ok(Some(want)), "{src:?}: at the budget");
        assert_eq!(
            at(n.saturating_sub(1)),
            Err(SyntaxError::LimitExceeded("bytes lexed per job")),
            "{src:?}: one byte under"
        );
    }
}

/// #556 R1.2: a token that fails to lex after charging an unchecked byte (`>x`: the `>`;
/// `<z`: the `z`) answers the budget's error when that byte was past the budget, and its
/// malformed error when it was not.
#[test]
fn lex_error_after_a_spent_budget_is_the_budget_error() {
    for (src, n, malformed) in [
        (&b">x"[..], 1, err("unexpected '>'", 0)),
        (b"<z", 2, err("invalid hexadecimal string", 1)),
    ] {
        let at = |slack| {
            let limits = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: slack,
                ..Limits::default()
            };
            parse_with(src, &limits)
        };
        assert_eq!(at(n), Err(malformed), "{src:?}: at the budget");
        assert_eq!(
            at(n.saturating_sub(1)),
            Err(SyntaxError::LimitExceeded("bytes lexed per job")),
            "{src:?}: one byte under"
        );
    }
}

/// #556 S1.2/S2.1: the `startxref` offset is read by the lexer alone (no parse), so a
/// malformed token there is checked by `next_token` itself: `startxref\n>` charges the newline
/// and the `>`, and answers the budget's error with 1 byte and the malformed error with 2.
#[test]
fn malformed_startxref_token_after_a_spent_budget_is_the_budget_error() {
    // `startxref\n(` and `startxref\n<` too: unterminated strings (S3.3, S4.3).
    for (data, malformed) in [
        (&b"startxref\n>"[..], err("unexpected '>'", 10)),
        (b"startxref\n(", err("unterminated literal string", 10)),
        (b"startxref\n<", err("unterminated hexadecimal string", 11)),
    ] {
        let at = |slack| {
            let limits = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: slack,
                ..Limits::default()
            };
            // The chain read's own check: since #1032 a `Malformed` answer starts the rebuild,
            // which charges more.
            chain_only(data, &limits, false).0
        };
        assert_eq!(at(2), Err(malformed), "{data:?}");
        assert_eq!(
            at(1),
            Err(SyntaxError::LimitExceeded("bytes lexed per job")),
            "{data:?}"
        );
    }
}

/// A one-object file: catalog `1 0 obj << /Type /Catalog /K [] >>`, its xref and trailer.
fn one_object_file() -> Vec<u8> {
    let mut f = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog /K [] >>\nendobj\n".to_vec();
    let xref_at = f.len();
    f.extend(b"xref\n0 2\n0000000000 65535 f\r\n0000000009 00000 n\r\n");
    f.extend(
        format!("trailer\n<< /Size 2 /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
    );
    f
}

/// #556: through `XrefDocument`, the trailer parse (which ends on `>>`) and `resolve` (whose
/// value ends on `>>`) answer only within the budget: each fits a budget of exactly the bytes
/// lexed so far and fails with one byte less (before, both succeeded 2 bytes over).
#[test]
fn xref_document_lex_budget_is_exact() {
    let f = one_object_file();
    let r = ObjRef {
        num: 1,
        generation: 0,
    };
    let doc = XrefDocument::parse(&f, &Limits::default()).expect("parses");
    let parsed = doc.read_state().0;
    let value = doc.resolve(r).expect("resolves");
    let total = doc.read_state().0;
    // Pinned, so an undercount in the lexer can't shift both budgets with it. The resolve
    // charges 41 bytes: `1 0 obj`, the LF and the dictionary (34), then the look-ahead that tells a
    // stream from a plain dictionary (#571): the LF and `endobj` (7).
    assert_eq!((parsed, total), (85, 126));
    let limits = |slack| Limits {
        lex_budget_factor: 0,
        lex_budget_slack: slack,
        ..Limits::default()
    };
    let spent = Err(SyntaxError::LimitExceeded("bytes lexed per job"));
    assert!(XrefDocument::parse(&f, &limits(parsed)).is_ok());
    assert_eq!(
        XrefDocument::parse(&f, &limits(parsed.saturating_sub(1))).map(|_| ()),
        spent
    );
    let at = XrefDocument::parse(&f, &limits(total)).expect("parses at the budget");
    assert_eq!(at.resolve(r), Ok(value));
    let under = XrefDocument::parse(&f, &limits(total.saturating_sub(1))).expect("parses");
    assert_eq!(under.resolve(r).map(|_| ()), spent);
}

/// `max_objects_per_parse` at a small exact boundary: `[1 2]` is 3 objects.
#[test]
fn objects_per_parse_limit_is_exact() {
    let at = |max| {
        let limits = Limits {
            max_objects_per_parse: max,
            ..Limits::default()
        };
        parse_with(b"[1 2]", &limits).map(|_| ())
    };
    assert_eq!(at(3), Ok(()));
    assert_eq!(
        at(2),
        Err(SyntaxError::LimitExceeded("objects in one parse"))
    );
}

/// `max_nesting_depth` at a small exact boundary: `[[1]]` is depth 2.
#[test]
fn nesting_depth_limit_is_exact() {
    let at = |max| {
        let limits = Limits {
            max_nesting_depth: max,
            ..Limits::default()
        };
        parse_with(b"[[1]]", &limits).map(|_| ())
    };
    assert_eq!(at(2), Ok(()));
    assert_eq!(at(1), Err(SyntaxError::LimitExceeded("nesting depth")));
}

/// `objects` written back to back after `prefix` (object `n` at the n-th offset, numbered from
/// 1), then an xref table whose entries carry `generations`, and a trailer.
fn xref_file(prefix: &[u8], objects: &[&[u8]], generations: &[u16]) -> Vec<u8> {
    let mut out = prefix.to_vec();
    let mut offsets = Vec::new();
    for body in objects {
        offsets.push(out.len());
        out.extend(*body);
    }
    // The table starts after the newline written before `xref`.
    let xref_at = out.len().saturating_add(1);
    let size = offsets.len().saturating_add(1);
    out.extend(format!("\nxref\n0 {size}\n0000000000 65535 f\r\n").as_bytes());
    for (o, g) in offsets.iter().zip(generations) {
        out.extend(format!("{o:010} {g:05} n\r\n").as_bytes());
    }
    out.extend(format!("trailer\n<< /Size {size} >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    out
}

fn r(num: u32, generation: u16) -> ObjRef {
    ObjRef { num, generation }
}

/// ISO 32000-2 §7.3.10: the object header must carry the referenced number and generation.
/// Each half of the check is tested with the other half matching.
#[test]
fn resolve_checks_both_header_numbers() {
    let header = |body: &[u8]| {
        let data = xref_file(b"%PDF-1.7\n", &[body], &[0]);
        let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
        doc.resolve(r(1, 0)).map(|o| (*o).clone())
    };
    assert_eq!(header(b"1 0 obj 7 endobj"), Ok(Object::Integer(7)));
    let mismatch = Err(err("object header does not match xref", 9));
    assert_eq!(header(b"1 1 obj 7 endobj"), mismatch);
    assert_eq!(header(b"2 0 obj 7 endobj"), mismatch);
}

/// A reference whose generation differs from the xref entry's is the null object, without
/// reading the object (ISO 32000-2 §7.3.10): on a fresh document, resolving it charges no byte
/// to the lexing budget and records no span. The entry's offset holds `1 3 obj`, so any token
/// read there charges at least one byte. The matching generation then reads the object, which
/// the same counters see.
#[test]
fn resolve_with_another_generation_is_null() {
    let data = xref_file(b"%PDF-1.7\n", &[b"1 3 obj 7 endobj"], &[3]);
    let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
    let before = doc.read_state();
    assert_eq!(doc.resolve(r(1, 0)).map(|o| (*o).clone()), Ok(Object::Null));
    assert_eq!(doc.read_state(), before);
    assert_eq!(
        doc.resolve(r(1, 3)).map(|o| (*o).clone()),
        Ok(Object::Integer(7))
    );
    let (lexed, spans) = doc.read_state();
    assert!(lexed > before.0, "{lexed} > {}", before.0);
    assert_eq!(spans, before.1.saturating_add(1));
}

/// Two objects that touch (the second starts at the byte where the first one's value ends)
/// don't overlap, in either resolve order; a span that ends one byte later would.
#[test]
fn adjacent_objects_do_not_overlap() {
    let data = xref_file(b"%PDF-1.7\n", &[b"1 0 obj<<>>", b"2 0 obj<<>>"], &[0, 0]);
    for order in [[1, 2], [2, 1]] {
        let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
        for num in order {
            let o = doc.resolve(r(num, 0)).map(|o| (*o).clone());
            assert_eq!(
                o,
                Ok(Object::Dict(crate::Dict::default())),
                "{order:?} {num}"
            );
        }
    }
}

/// One byte of overlap is rejected in either resolve order: object 1's value `/A2` ends one byte
/// after object 2 starts (at that `2`). This is the reject side of `adjacent_objects_do_not_overlap`.
#[test]
fn objects_overlapping_by_one_byte_are_rejected() {
    let data = xref_file(b"%PDF-1.7\n", &[b"1 0 obj /A", b"2 0 obj<<>>"], &[0, 0]);
    let (first, second) = (9, 19);
    let resolve = |doc: &XrefDocument, num| doc.resolve(r(num, 0)).map(|o| (*o).clone());
    let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
    assert_eq!(resolve(&doc, 1), Ok(Object::Name(b"A2".to_vec())));
    assert_eq!(
        resolve(&doc, 2),
        Err(err("indirect objects overlap", second))
    );
    let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
    assert_eq!(resolve(&doc, 2), Ok(Object::Dict(crate::Dict::default())));
    assert_eq!(
        resolve(&doc, 1),
        Err(err("indirect objects overlap", first))
    );
}

/// `max_xref_entries` at a small exact boundary in `XrefDocument::parse`, on a fully populated
/// table of 2 entries (the free head and object 1): a limit of 2 parses and 1 is refused. The
/// file has no `/Root`, so it opens no document; crates/jpdf-engine/tests/boundaries.rs has the
/// same pair on a one-page PDF that opens.
#[test]
fn xref_entry_limit_is_exact_on_a_complete_file() {
    let data = tiny_file();
    let at = |max_xref_entries| {
        let limits = Limits {
            max_xref_entries,
            ..Limits::default()
        };
        XrefDocument::parse(&data, &limits).map(|_| ())
    };
    assert_eq!(at(2), Ok(()));
    assert_eq!(
        at(1),
        Err(SyntaxError::LimitExceeded("cross-reference entries"))
    );
}

/// `startxref` is searched for in the last 64 KiB (`STARTXREF_WINDOW`): a keyword starting
/// exactly 64 KiB before the end is found, one byte earlier it is not.
#[test]
fn startxref_window_is_exact() {
    let at_distance = |distance: usize| {
        let mut data = b"xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 1 >>\n".to_vec();
        data.extend(b"startxref\n0\n%");
        let keyword_at = data.len().saturating_sub(b"startxref\n0\n%".len());
        data.resize(keyword_at.saturating_add(distance), b'x');
        (
            data.len(),
            XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
        )
    };
    assert_eq!(at_distance(64 * 1024).1, Ok(()));
    let (len, past) = at_distance(64 * 1024 + 1);
    assert_eq!(past, Err(err("startxref not found", len)));
}

/// ISO 32000-2 §7.2.3, Table 2: `)`, `{` and `}` end a name and are not tokens of their own
/// here. If one of them were a regular character, the name would swallow it and the array
/// would parse.
#[test]
fn closing_paren_and_braces_are_delimiters() {
    for (src, at) in [(&b"[/A)]"[..], 3), (b"[/A{]", 3), (b"[/A}]", 3)] {
        assert_eq!(
            parse(src),
            Err(err("unexpected delimiter", at)),
            "{}",
            String::from_utf8_lossy(src)
        );
    }
    assert_eq!(
        parse(b"[/A]"),
        Ok(Object::Array(vec![Object::Name(b"A".to_vec())]))
    );
}

/// Hex digits in either case (ISO 32000-2 §7.3.4.3, §7.3.5) and how two nibbles form a byte.
/// The `|` in `hi << 4 | lo` can't be told from `^` or `+` by any input: the shifted high
/// nibble has no low bits, so cargo-mutants' `|` → `^` mutants there are equivalent.
#[test]
fn hex_digits_of_both_cases_combine_into_bytes() {
    assert_eq!(parse(b"<6a6B>"), Ok(Object::String(b"jk".to_vec())));
    assert_eq!(parse(b"<ff>"), Ok(Object::String(vec![0xFF])));
    assert_eq!(parse(b"<f>"), Ok(Object::String(vec![0xF0])));
    assert_eq!(
        parse(b"/#ff#FF#3a"),
        Ok(Object::Name(vec![0xFF, 0xFF, b':']))
    );
    assert_eq!(parse(b"/#Fg"), Ok(Object::Name(b"#Fg".to_vec())));
}

/// A one-object file with an empty trailer; `startxref` names the xref table.
fn tiny_file() -> Vec<u8> {
    xref_file(b"%PDF-1.7\n", &[b"1 0 obj 7 endobj"], &[0])
}

/// `max_file_size` at the exact file length parses; one byte less refuses it before reading.
#[test]
fn xref_file_size_limit_is_exact() {
    let data = tiny_file();
    let at = |max_file_size| {
        let limits = Limits {
            max_file_size,
            ..Limits::default()
        };
        XrefDocument::parse(&data, &limits).map(|_| ())
    };
    assert_eq!(at(data.len()), Ok(()));
    assert_eq!(
        at(data.len().saturating_sub(1)),
        Err(SyntaxError::LimitExceeded("file size"))
    );
}

/// The `startxref` offset must be inside the file: in an 80-byte file, offset 79 (the last
/// byte) is, 80 (the file length) is not.
#[test]
fn startxref_offset_at_the_file_length_is_invalid() {
    let with_offset = |offset: usize| {
        let mut data = b"xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 1 >>\n".to_vec();
        let keyword_at = data.len();
        data.extend(format!("startxref\n{offset} ").as_bytes());
        // Pad with spaces until the file is exactly 80 bytes long.
        data.resize(80, b' ');
        (
            keyword_at,
            XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
        )
    };
    let (keyword_at, at_len) = with_offset(80);
    assert_eq!(at_len, Err(err("invalid startxref offset", keyword_at)));
    // One byte less points at the last byte, a space: the offset is accepted and the section
    // read there fails on its content instead.
    assert_eq!(with_offset(79).1, Err(err("expected 'xref'", 79)));
}

/// An in-use entry with a negative offset is not an entry (only a positive offset too large
/// for any accepted file reads as free).
#[test]
fn negative_xref_offset_is_an_invalid_entry() {
    let data = b"xref\n0 1\n-000000001 00000 n\r\ntrailer\n<< /Size 1 >>\nstartxref\n0\n%%EOF";
    assert_eq!(
        XrefDocument::parse(data, &Limits::default()).map(|_| ()),
        Err(err("invalid xref entry", 8))
    );
}

/// A subsection may end at the largest object number: the number advances only between
/// entries, so the last entry of `4294967295 1` doesn't overflow it.
#[test]
fn subsection_ending_at_the_largest_object_number_parses() {
    let data =
        b"xref\n4294967295 1\n0000000000 00000 f\r\ntrailer\n<< /Size 1 >>\nstartxref\n0\n%%EOF";
    let doc = XrefDocument::parse(data, &Limits::default()).map(|_| ());
    assert_eq!(doc, Ok(()));
    // Two entries from there do overflow it, after the first entry (read from byte 17).
    let two = b"xref\n4294967295 2\n0000000000 00000 f\r\n0000000000 00000 f\r\ntrailer\n<< >>\nstartxref\n0\n%%EOF";
    assert_eq!(
        XrefDocument::parse(two, &Limits::default()).map(|_| ()),
        Err(err("object number out of range", 17))
    );
}

/// ISO 32000-2 §7.3.3: a number has at least one digit. A lone sign or point is a keyword,
/// which is not an object, so the parser rejects it as one; with the digit count unchecked, `-`
/// would read as the integer 0 and `.` as a malformed real.
#[test]
fn sign_or_point_alone_is_not_a_number() {
    for src in [&b"-"[..], b"+", b"."] {
        assert_eq!(
            parse(src),
            Err(err("unexpected keyword", 0)),
            "{}",
            String::from_utf8_lossy(src)
        );
    }
    assert_eq!(parse(b"-0"), Ok(Object::Integer(0)));
    assert_eq!(parse(b"-.0"), Ok(Object::Real(0.0)));
}

/// #556: a generation token of 65 bytes ends the reference look-ahead (#113), and what the
/// bytes after the integer then are depends on where the integer stands. In an array they are
/// a 65-byte integer and a stray `R` (unexpected keyword); in a dictionary value the long
/// integer is read as the next key (not a name); at the top level of an indirect object the
/// value is the integer and nothing reads past it (`endobj` is not required). With 64 bytes all
/// three are the reference `7 3 R`.
#[test]
fn long_generation_token_in_every_position() {
    let generation = |len: usize| format!("{}3", "0".repeat(len.saturating_sub(1)));
    let r7_3 = Object::Ref(ObjRef {
        num: 7,
        generation: 3,
    });
    for (len, array, dict, top) in [
        (
            64,
            Ok(Object::Array(vec![r7_3.clone()])),
            Ok(Object::Dict(crate::Dict(vec![(
                b"K".to_vec(),
                r7_3.clone(),
            )]))),
            Ok(r7_3.clone()),
        ),
        (
            65,
            Err(err("unexpected keyword", 68)),
            Err(err("dictionary key is not a name", 6)),
            Ok(Object::Integer(7)),
        ),
    ] {
        let g = generation(len);
        assert_eq!(
            parse(format!("[7 {g} R]").as_bytes()),
            array,
            "{len}: array"
        );
        assert_eq!(
            parse(format!("<</K 7 {g} R>>").as_bytes()),
            dict,
            "{len}: dict"
        );
        // Through `resolve`: object 1 is `7 <generation> R`.
        let mut f = b"%PDF-1.7\n1 0 obj\n".to_vec();
        f.extend(format!("7 {g} R\nendobj\n").as_bytes());
        let xref_at = f.len();
        f.extend(b"xref\n0 2\n0000000000 65535 f\r\n0000000009 00000 n\r\n");
        f.extend(
            format!("trailer\n<< /Size 2 /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
        );
        let doc = XrefDocument::parse(&f, &Limits::default()).expect("parses");
        let got = doc.resolve(ObjRef {
            num: 1,
            generation: 0,
        });
        assert_eq!(got.map(|o| (*o).clone()), top, "{len}: top level");
    }
}

/// #556 S4.1: after a budget error, a resolve that lexes nothing still answers, and charges
/// nothing: a cached object, a missing one and a free one (both null, ISO 32000-2 §7.3.10).
#[test]
fn resolves_that_lex_nothing_answer_after_a_budget_error() {
    let mut f = b"%PDF-1.7\n".to_vec();
    let one = f.len();
    f.extend(b"1 0 obj\n<< /A 1 >>\nendobj\n");
    let two = f.len();
    f.extend(b"2 0 obj\n[1 2]\nendobj\n");
    let xref_at = f.len();
    f.extend(format!("xref\n0 3\n0000000000 65535 f\r\n{one:010} 00000 n\r\n").as_bytes());
    f.extend(format!("{two:010} 00000 n\r\ntrailer\n<< /Size 3 /Root 1 0 R >>\n").as_bytes());
    f.extend(format!("startxref\n{xref_at}\n%%EOF\n").as_bytes());
    let r = |num, generation| ObjRef { num, generation };
    let doc = XrefDocument::parse(&f, &Limits::default()).expect("parses");
    let first = doc.resolve(r(1, 0)).expect("resolves");
    assert!(doc.resolve(r(2, 0)).is_ok());
    let all = doc.read_state().0;
    let limits = Limits {
        lex_budget_factor: 0,
        lex_budget_slack: all.saturating_sub(1),
        ..Limits::default()
    };
    let doc = XrefDocument::parse(&f, &limits).expect("parses");
    assert_eq!(doc.resolve(r(1, 0)), Ok(first.clone()));
    assert_eq!(
        doc.resolve(r(2, 0)).map(|_| ()),
        Err(SyntaxError::LimitExceeded("bytes lexed per job"))
    );
    let spent = doc.read_state().0;
    assert_eq!(doc.resolve(r(1, 0)), Ok(first));
    assert_eq!(doc.resolve(r(3, 0)).map(|o| (*o).clone()), Ok(Object::Null));
    assert_eq!(
        doc.resolve(r(0, 65535)).map(|o| (*o).clone()),
        Ok(Object::Null)
    );
    assert_eq!(doc.read_state().0, spent);
}

/// #559 item 1, P22 (#976): ISO 32000-2 §7.3.7 leaves a repeated key undefined; `Dict::get`
/// answers with the last entry, as qpdf, mutool and pdfinfo do (specs/core/repeated-keys.md),
/// so a kid `<< /Type /Page /Type /Pages >>` is a node. Before #976 it answered the first.
#[test]
fn dict_get_returns_the_last_duplicate_key() {
    let o = parse(b"<< /Type /Page /N 1 /Type /Pages /N 2 >>").expect("parses");
    let d = o.as_dict().expect("a dictionary");
    assert_eq!(d.get(b"Type"), Some(&Object::Name(b"Pages".to_vec())));
    assert_eq!(d.get(b"N"), Some(&Object::Integer(2)));
    assert_eq!(d.get(b"Missing"), None);
    // A last null is no entry, and a first null is overridden.
    let o = parse(b"<< /K null /K 1 >>").expect("parses");
    assert_eq!(
        o.as_dict().and_then(|d| d.get(b"K")),
        Some(&Object::Integer(1))
    );
    let o = parse(b"<< /K 1 /K null >>").expect("parses");
    assert_eq!(o.as_dict().and_then(|d| d.get(b"K")), None);
    // The empty name is a key like any other (§7.3.5): its last entry answers (#750, S3.3 of
    // PR #749).
    let o = parse(b"<< / 1 / 2 >>").expect("parses");
    assert_eq!(
        o.as_dict().and_then(|d| d.get(b"")),
        Some(&Object::Integer(2))
    );
}

fn parse_with_room(src: &[u8], room: usize) -> Result<Object, SyntaxError> {
    parse_with(
        src,
        &Limits {
            max_string_bytes_per_parse: room,
            ..Limits::default()
        },
    )
}

/// #559 item 2: dictionary keys are charged to `max_string_bytes_per_parse` like any name:
/// two keys of 4 bytes in all fit a room of 4, one more key byte (in either key) does not.
#[test]
fn dictionary_keys_are_charged_to_the_string_room() {
    let room_err = Err(SyntaxError::LimitExceeded("string bytes in one object"));
    let fits = parse_with_room(b"<< /ab 1 /cd 2 >>", 4).expect("fits");
    assert_eq!(fits.as_dict().map(|d| d.0.len()), Some(2));
    assert_eq!(parse_with_room(b"<< /abc 1 /cd 2 >>", 4), room_err);
    assert_eq!(parse_with_room(b"<< /ab 1 /cde 2 >>", 4), room_err);
    // A nested dictionary's keys share the same room: two 1-byte keys fit a room of 2, a third
    // key after the nested dictionary closes does not.
    assert!(parse_with_room(b"<< /A << /B 1 >> >>", 2).is_ok());
    assert_eq!(parse_with_room(b"<< /A << /B 1 >> /C 2 >>", 2), room_err);
    // The same with the nested dictionary inside an array.
    assert!(parse_with_room(b"<< /A [<< /B 1 >>] >>", 2).is_ok());
    assert_eq!(parse_with_room(b"<< /A [<< /B 1 >>] /C 2 >>", 2), room_err);
    // A repeated key is charged again, never refunded (#750, S3.4 of PR #749): `A`, `B`, `B`
    // fit a room of 3, and `C` after them does not.
    assert!(parse_with_room(b"<< /A [<< /B 1 /B 2 >>] >>", 3).is_ok());
    assert_eq!(
        parse_with_room(b"<< /A [<< /B 1 /B 2 >>] /C 3 >>", 3),
        room_err
    );
}

/// A budget of exactly `max` lexed bytes, and the bytes `src` lexed before the parse answered.
fn lexed_at(src: &[u8], max: usize) -> (Result<Object, SyntaxError>, usize) {
    let limits = Limits {
        lex_budget_factor: 0,
        lex_budget_slack: max,
        ..Limits::default()
    };
    let budget = LexBudget::new(src.len(), &limits);
    let r = Parser::new(src, 0, &limits, &budget)
        .parse_object()
        .map_err(SyntaxError::from);
    (r, budget.used())
}

/// #559 item 3: the lexing budget stops a long whitespace run and a long comment while they
/// are scanned (exactly one byte past the budget), not after the run: at budgets of 9 and 10
/// a 1 000-byte run stops after 10 and 11 lexed bytes. A 10-byte input whose run comes before
/// a name parses at a budget of 10 and fails at 9; the checks on the name set that boundary,
/// and the stop counts are what pin the run's own checks.
#[test]
fn lexing_budget_stops_whitespace_and_comment_runs_mid_scan() {
    let spent = Err(SyntaxError::LimitExceeded("bytes lexed per job"));
    for src in [&b"        /A"[..], b"%123456\n/A"] {
        assert_eq!(src.len(), 10);
        let (r, used) = lexed_at(src, 10);
        assert_eq!((r, used), (Ok(Object::Name(b"A".to_vec())), 10), "{src:?}");
        assert_eq!(lexed_at(src, 9).0, spent, "{src:?}");
    }
    // Every white-space character of ISO 32000-2 §7.2.3 Table 1 (#750, S3.5 of PR #749).
    let runs = [0x00, 0x09, 0x0A, 0x0C, 0x0D, 0x20].map(|w| [&vec![w; 1000][..], b"1"].concat());
    let comment = [&b"%"[..], &vec![b'c'; 1000], b"\n1"].concat();
    for src in runs.into_iter().chain([comment]) {
        for max in [9, 10] {
            let (r, used) = lexed_at(&src, max);
            assert_eq!(r, spent, "{:?} at {max}", src.first());
            // The check before each byte stops the scan once byte `max + 1` is charged.
            assert_eq!(used, max + 1, "{:?} at {max}", src.first());
        }
    }
}

/// #559 item 4: every escape of ISO 32000-2 §7.3.4.2 Table 3 (an octal one included; their
/// digit bounds are in `lexer::tests::octal_escape_bounds`), an unknown escape, and the
/// backslash line continuation after LF, CR and CR LF.
#[test]
fn literal_string_escape_table() {
    let string = |b: &[u8]| Ok(Object::String(b.to_vec()));
    let cases: &[(&[u8], &[u8])] = &[
        (b"(\\n\\r\\t\\b\\f)", b"\n\r\t\x08\x0C"),
        (b"(\\(\\)\\\\)", b"()\\"),
        (b"(\\q)", b"q"),
        (b"(\\8)", b"8"),
        (b"(\\9)", b"9"),
        (b"(\\101)", b"A"),
        (b"(a\\\nb)", b"ab"),
        (b"(a\\\rb)", b"ab"),
        (b"(a\\\r\nb)", b"ab"),
    ];
    for (src, want) in cases {
        assert_eq!(parse(src), string(want), "{}", src.escape_ascii());
    }
}

/// #559 item 5: the white-space characters of ISO 32000-2 §7.2.3 Table 1 separate tokens, a
/// comment ends at CR as well as LF (§7.2.4), and `(` ends a regular run (Table 2).
#[test]
fn character_classes_separate_tokens() {
    let ints = |n: i64| Ok(Object::Array((1..=n).map(Object::Integer).collect()));
    assert_eq!(parse(b"[1\x002\t3\n4\x0C5\r6 7]"), ints(7));
    assert_eq!(parse(b"[1 %c\r2]"), ints(2));
    assert_eq!(parse(b"[1 %c\n2]"), ints(2));
    // `%` is a delimiter too: it ends the integer before it.
    assert_eq!(parse(b"[1%c\n2]"), ints(2));
    assert_eq!(
        parse(b"[/A%c\n2]"),
        Ok(Object::Array(vec![
            Object::Name(b"A".to_vec()),
            Object::Integer(2)
        ]))
    );
    // A comment right after `/` ends the name: it is the empty name (#750, S3.7 of PR #749).
    assert_eq!(
        parse(b"[/%c\n2]"),
        Ok(Object::Array(vec![
            Object::Name(Vec::new()),
            Object::Integer(2)
        ]))
    );
    assert_eq!(
        parse(b"[1(x)]"),
        Ok(Object::Array(vec![
            Object::Integer(1),
            Object::String(b"x".to_vec())
        ]))
    );
}

/// #559 item 6: this parser reads a reference's number as `u32` and its generation as `u16`
/// (ISO 32000-2 §7.3.10 asks for a positive and a non-negative integer; §7.5.4 caps a
/// generation at 65 535): both largest values make a reference, one past either end of the
/// generation, or past the number's top, is invalid.
#[test]
fn reference_numbers_are_exact_at_their_type_edges() {
    let at_edge = Object::Ref(ObjRef {
        num: u32::MAX,
        generation: u16::MAX,
    });
    assert_eq!(parse(b"4294967295 65535 R"), Ok(at_edge));
    assert_eq!(
        parse(b"0 0 R"),
        Ok(Object::Ref(ObjRef {
            num: 0,
            generation: 0
        }))
    );
    // `-0` and `-00` are the generation 0 (#750, S3.8 of PR #749).
    for zero in [&b"1 -0 R"[..], b"1 -00 R"] {
        assert_eq!(
            parse(zero),
            Ok(Object::Ref(ObjRef {
                num: 1,
                generation: 0
            })),
            "{zero:?}"
        );
    }
    for past in [&b"4294967296 0 R"[..], b"1 65536 R", b"1 -1 R"] {
        assert_eq!(
            parse(past),
            Err(err("invalid object reference", 0)),
            "{past:?}"
        );
    }
}

/// A string room of `room` bytes and a budget of exactly `max` lexed bytes; the result and the
/// bytes lexed before the parse answered.
fn lexed_in(src: &[u8], room: usize, max: usize) -> (Result<Object, SyntaxError>, usize) {
    let limits = Limits {
        lex_budget_factor: 0,
        lex_budget_slack: max,
        max_string_bytes_per_parse: room,
        ..Limits::default()
    };
    let budget = LexBudget::new(src.len(), &limits);
    let r = Parser::new(src, 0, &limits, &budget)
        .parse_object()
        .map_err(SyntaxError::from);
    (r, budget.used())
}

/// A literal string of `n` plain bytes (none of `(`, `)`, `\` and CR).
fn plain_string(n: usize) -> Vec<u8> {
    [&b"("[..], &vec![b'p'; n], b")"].concat()
}

/// The numbers of a space-separated list.
fn numbers(list: &str) -> impl Iterator<Item = usize> + '_ {
    list.split(' ').filter_map(|m| m.parse().ok())
}

/// #1456: a literal string's plain bytes are copied in spans of up to 64 KiB, and the lexing
/// budget still stops it where the byte-by-byte loop did: a budget of `max` under the input's
/// length fails after `max + 1` lexed bytes, at budgets around the span boundaries (65 536 and
/// 131 072 bytes and their neighbours) and at the string's end; the whole string parses at a
/// budget of exactly its length. The byte loop gave the same counts.
#[test]
fn lexing_budget_stops_a_long_string_at_the_byte_loops_count() {
    let spent = Err(SyntaxError::LimitExceeded("bytes lexed per job"));
    let n = 140_000;
    let src = plain_string(n);
    let budgets = "0 1 2 65535 65536 65537 65538 131071 131072 131073 131074 140000 140001";
    for max in numbers(budgets) {
        assert_eq!(
            lexed_in(&src, usize::MAX, max),
            (spent.clone(), max + 1),
            "{max}"
        );
    }
    let whole = (Ok(Object::String(vec![b'p'; n])), src.len());
    assert_eq!(lexed_in(&src, usize::MAX, src.len()), whole);
}

/// #1456: the string room stops a long literal string where the byte-by-byte loop did: a room
/// under the string's length fails after the `(` and `room + 1` string bytes, around the span
/// boundaries too; a room of exactly the string's length passes. The byte loop gave the same
/// counts.
#[test]
fn string_room_stops_a_long_string_at_the_byte_loops_count() {
    let room_err = Err(SyntaxError::LimitExceeded("string bytes in one object"));
    let n = 140_000;
    let src = plain_string(n);
    for room in numbers("0 1 65534 65535 65536 65537 131071 131072 139999") {
        assert_eq!(
            lexed_in(&src, room, usize::MAX),
            (room_err.clone(), room + 2),
            "{room}"
        );
    }
    let whole = (Ok(Object::String(vec![b'p'; n])), src.len());
    assert_eq!(lexed_in(&src, n, usize::MAX), whole);
}

/// #1456: the bytes that end a span read as before (ISO 32000-2 §7.3.4.2): CR LF and a lone CR
/// as LF, a nested pair of parentheses, escapes and a line continuation; the CR LF right after
/// a run of 65 535 plain bytes and the nested `(` right after one of 65 537, one byte either
/// side of 64 KiB.
#[test]
fn a_long_string_with_specials_after_its_spans_decodes_as_before() {
    let a = vec![b'a'; 65_535];
    let b = vec![b'b'; 65_537];
    let parts: [(&[u8], &[u8]); 7] = [
        (&a, &a),
        (b"\r\n", b"\n"),
        (&b, &b),
        (b"(x)", b"(x)"),
        (b"\\)\\n\\101", b")\nA"),
        (b"\r", b"\n"),
        (b"\\\r\nend", b"end"),
    ];
    let mut src = b"(".to_vec();
    let mut want = Vec::new();
    for (raw, decoded) in parts {
        src.extend_from_slice(raw);
        want.extend_from_slice(decoded);
    }
    src.extend_from_slice(b")");
    let got = lexed_in(&src, usize::MAX, usize::MAX);
    assert_eq!(got, (Ok(Object::String(want)), src.len()));
}

/// #1456: a string's buffer grows as one push per byte grew it, by doubling, also when a span
/// starts off a power of two: `abc)` (4 bytes, the last an escape) and then 200 000 plain bytes
/// end at a capacity of 2^18, the power of two over 200 004; a span that grew the buffer for
/// itself (`extend_from_slice`, to `len + span`) would have put it at 65 540 × 4 = 262 160.
#[test]
fn a_long_strings_buffer_doubles_as_the_byte_loops_did() {
    let src = [&b"(abc\\)"[..], &vec![b'p'; 200_000], b")"].concat();
    let (r, _) = lexed_in(&src, usize::MAX, usize::MAX);
    let Ok(Object::String(s)) = r else {
        panic!("{r:?}");
    };
    assert_eq!((s.len(), s.capacity()), (200_004, 1 << 18));
}
