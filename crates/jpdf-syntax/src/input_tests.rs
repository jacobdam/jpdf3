//! `Input` and the reader on a chunk store (specs/core/reader-input.md).

use super::*;
use crate::lexer::{LexBudget, ParseError, Parser, Search, Token};
use crate::{Limits, ObjRef, Object, XrefDocument};

/// A store for `data` holding only the chunks in `held`.
fn partial(data: &[u8], held: &[usize]) -> FileBytes {
    let limits = Limits::default();
    let mut bytes = FileBytes::new(data.len() as u64, &limits).expect("store");
    for &i in held {
        let span = bytes.chunk_span(i).expect("chunk");
        bytes.supply(i, &data[span]).expect("supplied");
    }
    bytes
}

/// The chunks a `NeedData` names, or `None` for any other answer.
fn missing<T>(got: Result<T, SyntaxError>) -> Option<Vec<usize>> {
    match got {
        Err(SyntaxError::NeedData(set)) => Some(set.as_slice().to_vec()),
        _ => None,
    }
}

fn obj(num: u32) -> ObjRef {
    ObjRef { num, generation: 0 }
}

/// `len`, `byte`, `read`, `held` and `prefix` answer alike on a slice and on a full store, at
/// every boundary: the chunk edge, the last byte, the length, past it.
#[test]
fn a_slice_and_a_full_store_answer_alike() {
    let data: Vec<u8> = (0..CHUNK + 10)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect();
    let bytes = FileBytes::whole(&data, &Limits::default()).expect("store");
    let (a, b) = (Input::from(&data), Input::from(&bytes));
    assert_eq!((a.len(), b.len()), (data.len(), data.len()));
    let len = data.len();
    for at in [0, CHUNK - 1, CHUNK, len - 1, len, len + 1, usize::MAX] {
        assert_eq!(a.byte(at), b.byte(at), "byte {at}");
        assert_eq!(
            a.byte(at).expect("byte"),
            data.get(at).copied(),
            "byte {at}"
        );
    }
    for range in [
        0..0,
        0..CHUNK,
        CHUNK - 1..CHUNK + 1,
        CHUNK..len,
        len..len,
        len - 1..len + 1,
        std::ops::Range { start: 5, end: 3 },
    ] {
        let (x, y) = (a.read(range.clone()), b.read(range.clone()));
        assert_eq!(
            x.as_ref().map(|s| s.as_deref()),
            y.as_ref().map(|s| s.as_deref()),
            "{range:?}"
        );
        assert_eq!(
            x.expect("read").as_deref(),
            data.get(range.clone()),
            "{range:?}"
        );
    }
    // Within one chunk a store read borrows; across chunks it copies.
    assert!(matches!(b.read(1..3), Ok(Some(FileSlice::Borrowed(_)))));
    assert!(matches!(
        b.read(CHUNK - 1..CHUNK + 1),
        Ok(Some(FileSlice::Copied(_)))
    ));
    // `held`: the whole slice; the store's chunk that holds the byte, from its start.
    assert_eq!(
        a.held(CHUNK).expect("held").map(|(s, r)| (s, r.len())),
        Some((0, len))
    );
    assert_eq!(
        b.held(3).expect("held").map(|(s, r)| (s, r.len())),
        Some((0, CHUNK))
    );
    assert_eq!(
        b.held(CHUNK).expect("held").map(|(s, r)| (s, r.len())),
        Some((CHUNK, 10))
    );
    assert_eq!(b.held(len).expect("held"), None);
    // A prefix keeps the offsets and cuts the length, on both.
    // `held` gives the slice's whole prefix, and the store's last chunk cut to it.
    for (input, run) in [(a, CHUNK + 1), (b, 1)] {
        let cut = input.prefix(CHUNK + 1).expect("prefix");
        assert_eq!(cut.len(), CHUNK + 1);
        assert_eq!(cut.byte(CHUNK).expect("byte"), data.get(CHUNK).copied());
        assert_eq!(cut.byte(CHUNK + 1).expect("byte"), None);
        assert_eq!(cut.read(CHUNK..CHUNK + 2).expect("read"), None);
        assert_eq!(
            cut.held(CHUNK).expect("held").map(|(_, r)| r.len()),
            Some(run)
        );
        assert!(input.prefix(len).is_some());
        assert!(input.prefix(len + 1).is_none());
    }
}

/// A read that touches a chunk not held is `NeedData` naming the missing chunks of that range
/// and only those; a read within held chunks, or past the length, asks for nothing.
#[test]
fn a_missing_chunk_is_need_data() {
    let data = vec![b' '; 3 * CHUNK];
    let bytes = partial(&data, &[1]);
    let input = Input::from(&bytes);
    assert_eq!(input.byte(CHUNK), Ok(Some(b' ')));
    assert_eq!(missing(input.byte(CHUNK - 1)), Some(vec![0]));
    assert_eq!(missing(input.byte(2 * CHUNK)), Some(vec![2]));
    assert_eq!(missing(input.held(0)), Some(vec![0]));
    assert_eq!(
        missing(input.read(CHUNK - 1..2 * CHUNK + 1)),
        Some(vec![0, 2])
    );
    assert_eq!(
        input.read(CHUNK..2 * CHUNK).map(|r| r.map(|s| s.len())),
        Ok(Some(CHUNK))
    );
    assert_eq!(input.byte(3 * CHUNK), Ok(None));
    assert_eq!(input.read(0..3 * CHUNK + 1).map(|r| r.is_none()), Ok(true));
}

/// What one parse of `input` from 0 answers: the object, where the lexer stopped and the bytes
/// and objects charged.
fn parse_at(input: Input<'_>, len: usize) -> (Result<Object, SyntaxError>, usize, usize, usize) {
    let limits = Limits::default();
    let budget = LexBudget::new(len, &limits);
    let mut p = Parser::new(input, 0, &limits, &budget);
    let got = p.parse_object().map_err(SyntaxError::from);
    (got, p.lexer.pos(), budget.used(), budget.objects())
}

/// The lexer and the parser read a value the same from a slice and from a store, wherever the
/// chunk boundary falls in it: for each token kind, the value is padded so that the boundary
/// lies before each of its bytes in turn, and the object, the position and both charges are
/// compared. A value the slice can't read fails the same way from the store.
#[test]
fn every_token_reads_alike_across_a_chunk_boundary() {
    let values = [
        "12345",
        "-17",
        "+.5",
        "3.25",
        "/Name",
        "/A#20B",
        "/A#2",
        "(a\\101\\nb)",
        "(x\r\ny)",
        "((a)b)",
        "<41 42 4>",
        "<4142>",
        "true",
        "false",
        "null",
        "[1 2 R]",
        "[1 0 R 7]",
        "<< /K [1 (s)] /L << >> >>",
        "% c\n42",
        "1 0 R",
        "1 % c\n 0 R",
        "keywordlongerthan16",
        "(open",
        "<4z>",
        ">x",
        "<< /K",
        "99999999999999999999",
    ];
    for value in values {
        for k in 0..=value.len() {
            // The boundary lies before byte k of the value.
            let mut data = vec![b' '; CHUNK - k];
            data.extend(value.as_bytes());
            data.extend(b" ");
            let bytes = FileBytes::whole(&data, &Limits::default()).expect("store");
            let want = parse_at(Input::from(&data), data.len());
            let got = parse_at(Input::from(&bytes), data.len());
            assert_eq!(got, want, "{value:?} with the boundary before byte {k}");
        }
    }
}

/// A token that runs into a chunk not held stops with `NeedData` for that chunk, never a
/// malformed or shorter token: the lexer passes it on as a `Stop`.
#[test]
fn a_token_into_a_missing_chunk_is_need_data() {
    for value in [
        "12345", "/Name", "(string)", "<4142>", "true", "[1 2]", "1 0 R", "% c\n1",
    ] {
        let mut data = vec![b' '; CHUNK - 2];
        data.extend(value.as_bytes());
        data.extend(vec![b' '; CHUNK]);
        let bytes = partial(&data, &[0]);
        let limits = Limits::default();
        let budget = LexBudget::new(data.len(), &limits);
        let mut p = Parser::new(&bytes, 0, &limits, &budget);
        let got = p.parse_object();
        assert!(
            matches!(got, Err(ParseError::Stop(_))),
            "{value:?}: {got:?}"
        );
        assert_eq!(
            missing(got.map_err(SyntaxError::from)),
            Some(vec![1]),
            "{value:?}"
        );
    }
}

/// `find` and `find_first_of` find a needle that straddles a boundary, charge and move as on a
/// slice, and a search that reaches a missing chunk is `NeedData`.
#[test]
fn a_search_crosses_chunks() {
    for k in 0..=9 {
        let mut data = vec![b'x'; CHUNK - k];
        data.extend(b"endstream trailer");
        let bytes = FileBytes::whole(&data, &Limits::default()).expect("store");
        let run = |input: Input<'_>| {
            let limits = Limits::default();
            let budget = LexBudget::new(data.len(), &limits);
            let mut p = Parser::new(input, 3, &limits, &budget);
            let one = p.lexer.find(b"endstream");
            let two = p.lexer.find_first_of(&[b"nothing", b"trailer"]);
            let three = p.lexer.find(b"absent");
            (one, two, three, p.lexer.pos(), budget.used())
        };
        let want = run(Input::from(&data));
        assert_eq!(want.0, Ok(Some(CHUNK - k)), "{k}");
        assert_eq!(run(Input::from(&bytes)), want, "{k}");
    }
    let mut data = vec![b'x'; 2 * CHUNK];
    data.extend(b"endstream");
    let bytes = partial(&data, &[0, 2]);
    let limits = Limits::default();
    let budget = LexBudget::new(data.len(), &limits);
    let mut p = Parser::new(&bytes, 0, &limits, &budget);
    assert_eq!(missing(p.lexer.find(b"endstream")), Some(vec![1]));
}

/// A keyword keeps its bytes up to 16 of them; a longer one equals no keyword a reader
/// compares, and its length is kept.
#[test]
fn a_keyword_is_compared_whole() {
    let limits = Limits::default();
    for (src, is_obj, bytes) in [
        (&b"obj "[..], true, Some(&b"obj"[..])),
        (b"objx ", false, Some(b"objx")),
        (b"abcdefghijklmnop ", false, Some(b"abcdefghijklmnop")),
        (b"abcdefghijklmnopq ", false, None),
    ] {
        let budget = LexBudget::new(src.len(), &limits);
        let mut p = Parser::new(src, 0, &limits, &budget);
        let Ok(Some(Token::Keyword(w))) = p.lexer.next_token() else {
            panic!("{src:?}");
        };
        assert_eq!(w.is(b"obj"), is_obj, "{src:?}");
        assert_eq!(w.bytes(), bytes, "{src:?}");
    }
}

/// A file laid out over three chunks, its table, objects and a stream across the boundaries,
/// reads the same from a copied store (`parse`), a moved one (`FileBytes::from_vec`) and object
/// by object; a stream's data across a boundary is a charged copy with the file's bytes.
#[test]
fn a_document_over_chunks_reads_alike_from_every_store() {
    let mut f = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    let pad = |f: &mut Vec<u8>, to: usize| f.extend(vec![b'\n'; to - f.len()]);
    pad(&mut f, CHUNK - 7);
    offsets.push(f.len());
    f.extend(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    offsets.push(f.len());
    let body = vec![b'z'; CHUNK];
    f.extend(format!("2 0 obj\n<< /Length {} >>\nstream\n", body.len()).as_bytes());
    let data_at = f.len();
    f.extend(&body);
    f.extend(b"\nendstream\nendobj\n");
    // The table straddles the boundary between chunks 2 and 3.
    pad(&mut f, 3 * CHUNK - 30);
    let xref_at = f.len();
    f.extend(b"xref\n0 3\n0000000000 65535 f\r\n");
    for o in &offsets {
        f.extend(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    f.extend(
        format!("trailer\n<< /Size 3 /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
    );
    let limits = Limits::default();
    let copied = XrefDocument::parse(&f, &limits, crate::nd()).expect("parses");
    let moved = XrefDocument::parse_bytes(
        FileBytes::from_vec(f.clone(), &limits).expect("store"),
        &limits,
        crate::nd(),
    )
    .expect("parses");
    for doc in [&copied, &moved] {
        assert!(doc.recovery().is_intact());
        let one = doc.resolve(obj(1)).expect("resolves");
        assert_eq!(
            one.as_dict()
                .and_then(|d| d.get(b"Type"))
                .and_then(Object::as_name),
            Some(&b"Catalog"[..])
        );
        let two = doc.resolve(obj(2)).expect("resolves");
        let stream = two.as_stream().expect("stream");
        assert_eq!(stream.data, data_at..data_at + body.len());
        let got = doc.stream_data(stream).expect("data");
        assert!(matches!(got, FileSlice::Copied(_)));
        assert_eq!(&*got, &body[..]);
    }
    assert_eq!(copied.lexed(), moved.lexed());
    assert_eq!(copied.retained_bytes(), moved.retained_bytes());
}

/// `from_vec` holds every chunk without copying (its charges hold no copy): the store reads
/// the vector's bytes, and its length checks are `new`'s, as `whole`'s are.
#[test]
fn from_vec_holds_every_chunk() {
    let limits = Limits::default();
    for len in [0, 1, CHUNK, CHUNK + 1, 3 * CHUNK - 1] {
        let data: Vec<u8> = (0..len).map(|i| u8::try_from(i % 253).unwrap()).collect();
        // No copy: the charges are the buffer's `Arc` and one map entry per chunk, where
        // `whole` sizes, extends, wraps and inserts each chunk.
        let before = crate::mem::charges();
        let bytes = FileBytes::from_vec(data.clone(), &limits).expect("store");
        let count = bytes.chunk_count();
        assert_eq!(crate::mem::charges() - before, 1 + count, "{len}");
        let before = crate::mem::charges();
        drop(FileBytes::whole(&data, &limits).expect("store"));
        assert_eq!(crate::mem::charges() - before, 4 * count, "{len}");
        assert_eq!(bytes.len(), len);
        assert!((0..bytes.chunk_count()).all(|i| bytes.is_held(i)), "{len}");
        assert!(!bytes.is_held(bytes.chunk_count()));
        assert_eq!(
            bytes.read(0..len).expect("read").as_deref(),
            Some(&data[..]),
            "{len}"
        );
    }
    let small = Limits {
        max_file_size: 10,
        ..Limits::default()
    };
    assert!(FileBytes::from_vec(vec![0; 10], &small).is_ok());
    assert!(FileBytes::whole(&[0; 10], &small).is_ok());
    assert_eq!(
        FileBytes::from_vec(vec![0; 11], &small).map(|_| ()),
        Err(SyntaxError::LimitExceeded("file size"))
    );
    assert_eq!(
        FileBytes::whole(&[0; 11], &small).map(|_| ()),
        Err(SyntaxError::LimitExceeded("file size"))
    );
}

/// A search split at stops (the rebuild scan's batches, `Lexer::find_first_of_before`) finds
/// what one search finds and charges, in all, what it charges, at every stop step: on a needle
/// before the end, one that starts right before a stop and ends after it, none at all, and a
/// budget that runs out inside the search (one byte past it charged, as one search does).
#[test]
fn a_search_split_at_stops_charges_as_one() {
    let found = b"xx%xxxxobjtrailerx".to_vec();
    let none = b"xxxxxxxxxxxxxxx".to_vec();
    let cases = [
        (&found, 64),
        (&none, 64),
        (&none, 9),
        (&found, 9),
        (&found, 8),
    ];
    for (data, slack) in cases {
        let limits = Limits {
            lex_budget_factor: 0,
            lex_budget_slack: slack,
            ..Limits::default()
        };
        let needles: [&[u8]; 2] = [b"obj", b"trailer"];
        let whole = {
            let budget = LexBudget::new(data.len(), &limits);
            let mut p = Parser::new(Input::from(data), 1, &limits, &budget);
            let got = p.lexer.find_first_of(&needles);
            (got, budget.used())
        };
        // `obj` is at 7 to 10, nine bytes from the start at 1: a budget of 9 finds it, one of 8
        // runs out inside it (one byte past it charged).
        if data == &found && slack == 9 {
            assert_eq!(whole, (Ok(Some((7, 0))), 9));
        }
        if data == &found && slack == 8 {
            let spent = SyntaxError::LimitExceeded("bytes lexed per job");
            assert_eq!(whole, (Err(spent), 9));
        }
        for step in 1..=data.len() {
            let budget = LexBudget::new(data.len(), &limits);
            let mut p = Parser::new(Input::from(data), 1, &limits, &budget);
            let mut stops = 0;
            let got = loop {
                let stop = p.lexer.pos() + step;
                match p.lexer.find_first_of_before(&needles, stop) {
                    Ok(Search::Stopped) => {
                        assert_eq!(p.lexer.pos(), stop);
                        stops += 1;
                    }
                    Ok(Search::Found(at, which)) => break Ok(Some((at, which))),
                    Ok(Search::End) => break Ok(None),
                    Err(e) => break Err(e),
                }
            };
            assert_eq!((got, budget.used()), whole, "{data:?} {slack} {step}");
            // The search starts at offset 1, where no needle starts, so a step of one byte
            // (a stop at 2) stops before any answer.
            assert!(step > 1 || stops > 0, "{data:?} {slack}");
        }
    }
}

/// The scan's batch (ADR 0045 point 8): every chunk the read named, and the chunks not held
/// among the 16 from its first on, below the chunk count; nothing held is named.
#[test]
fn the_batch_names_the_chunks_forward() {
    let data = vec![b'x'; 40 * CHUNK - 7];
    let ask = |held: &[usize], range: Range<usize>| {
        let bytes = partial(&data, held);
        let Err(SyntaxError::NeedData(need)) = Input::from(&bytes).read(range) else {
            panic!("a NeedData");
        };
        Input::from(&bytes)
            .forward(&need, 16)
            .map(|set| set.as_slice().to_vec())
    };
    let span = |a: usize, b: usize| a * CHUNK..b * CHUNK;
    let list = |r: Range<usize>| r.collect::<Vec<_>>();
    // From chunk 0, sixteen; one held among them is left out, and none is added in its place.
    assert_eq!(ask(&[], span(0, 1)), Ok(list(0..16)));
    assert_eq!(
        ask(&[3, 16], span(0, 1)),
        Ok([&[0, 1, 2][..], &list(4..16)].concat())
    );
    // At the file's end, fewer: 37, 38 and 39 (the short last chunk).
    assert_eq!(ask(&[], 37 * CHUNK..data.len()), Ok(list(37..40)));
    // A read over more than sixteen chunks names them all, and nothing past them.
    assert_eq!(ask(&[], span(2, 22)), Ok(list(2..22)));
    // A read whose chunks are apart (chunk 6 held): both, then forward from the first.
    assert_eq!(ask(&[6], span(5, 8)), Ok([&[5][..], &list(7..21)].concat()));
    // A slice holds every byte: it adds nothing to what it is given.
    let bytes = partial(&data, &[]);
    let Err(SyntaxError::NeedData(need)) = Input::from(&bytes).read(span(0, 1)) else {
        panic!("a NeedData");
    };
    let got = Input::from(&data).forward(&need, 16);
    assert_eq!(got.map(|s| s.as_slice().to_vec()), Ok(vec![0]));
}
