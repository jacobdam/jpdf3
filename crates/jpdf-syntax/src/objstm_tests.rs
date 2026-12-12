//! Object streams (#576 part 1; ISO 32000-2 §7.5.7; specs/core/xref.md, Object streams): one
//! test per set the reader distinguishes (the object stream's dictionary, its offset table, a
//! slot's bounds, the entry against the table, where the object stream is, lengths read
//! through one, the table cache, the encrypted document, the limits).

use std::sync::Arc;

use crate::doc_state::{Event, Key};
use crate::encrypted::Decryptor;
use crate::objstm::{ENCRYPTED, FILTERED, WIDE};
use crate::xref::retained_cost;
use crate::{
    Limits, ObjRef, Object, Opened, Recovery, SyntaxError, Tolerance, Tolerances, XrefDocument,
};

/// Where object 1, the object stream of every fixture, starts: after `%PDF-1.7\n`.
const AT: usize = 9;

fn obj(num: u32) -> ObjRef {
    ObjRef { num, generation: 0 }
}

fn bad(what: &'static str, offset: usize) -> SyntaxError {
    SyntaxError::Malformed { what, offset }
}

fn string(s: &str) -> Object {
    Object::String(s.as_bytes().to_vec())
}

/// The dictionary entries (`/Type /ObjStm /N /First`) and data of an object stream holding
/// `objects` (number, text), each object followed by one space.
pub(crate) fn objstm(objects: &[(u32, &str)]) -> (String, Vec<u8>) {
    let mut table = String::new();
    let mut body = String::new();
    for (num, text) in objects {
        table.push_str(&format!("{num} {} ", body.len()));
        body.push_str(text);
        body.push(' ');
    }
    let dict = format!("/Type /ObjStm /N {} /First {}", objects.len(), table.len());
    (dict, format!("{table}{body}").into_bytes())
}

/// The stream number of a row that [`file_with`] writes as type 1.
const IN_USE: u32 = u32::MAX;

/// A file: object 1 the stream with dictionary entries `dict` (`/Length` added unless `dict`
/// has one) and `data`, object 2 `extra`, then the cross-reference stream (object 3, `/W [1 4
/// 4]`): 0 free, 1 to 3 in use, then a type 2 row per `(number, stream, index)` of
/// `compressed`, one subsection each, `/Size` one past the largest number (a stream of
/// [`IN_USE`] makes the row type 1, at the first `number 0 obj` in the file, generation
/// `index`). `trailer` goes into its dictionary.
fn file_with(
    dict: &str,
    data: &[u8],
    extra: &str,
    compressed: &[(u32, u32, u32)],
    trailer: &str,
) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let length = if dict.contains("/Length") {
        String::new()
    } else {
        format!(" /Length {}", data.len())
    };
    out.extend(format!("1 0 obj\n<< {dict}{length} >>\nstream\n").as_bytes());
    out.extend(data);
    out.extend(b"\nendstream\nendobj\n");
    let two = out.len();
    out.extend(format!("2 0 obj\n{extra}\nendobj\n").as_bytes());
    let three = out.len();
    let row = |kind: u8, f2: usize, f3: u32| {
        let f2 = u32::try_from(f2).unwrap();
        [
            vec![kind],
            f2.to_be_bytes().to_vec(),
            f3.to_be_bytes().to_vec(),
        ]
        .concat()
    };
    let mut records = [
        row(0, 0, 65535),
        row(1, AT, 0),
        row(1, two, 0),
        row(1, three, 0),
    ]
    .concat();
    let mut index = String::from("0 4");
    let mut size = 4;
    for (num, stream, i) in compressed {
        if *stream == IN_USE {
            records.extend(row(1, find(&out, &format!("{num} 0 obj")), *i));
        } else {
            records.extend(row(2, usize::try_from(*stream).unwrap(), *i));
        }
        index.push_str(&format!(" {num} 1"));
        size = size.max(num.saturating_add(1));
    }
    out.extend(
        format!(
            "3 0 obj\n<< /Type /XRef /Size {size} /W [1 4 4] /Index [{index}] {trailer} /Length {} \
             >>\nstream\n",
            records.len()
        )
        .as_bytes(),
    );
    out.extend(&records);
    out.extend(format!("\nendstream\nendobj\nstartxref\n{three}\n%%EOF\n").as_bytes());
    out
}

pub(crate) fn file(
    dict: &str,
    data: &[u8],
    extra: &str,
    compressed: &[(u32, u32, u32)],
) -> Vec<u8> {
    file_with(dict, data, extra, compressed, "")
}

/// The usual objects: 4 a string, 5 a dictionary with a reference, 6 an array.
pub(crate) const USUAL: [(u32, &str); 3] = [(4, "(four)"), (5, "<< /Kid 4 0 R >>"), (6, "[1 2]")];

/// A file whose object stream holds [`USUAL`], each object at its index.
fn usual() -> Vec<u8> {
    let (dict, data) = objstm(&USUAL);
    file(&dict, &data, "null", &[(4, 1, 0), (5, 1, 1), (6, 1, 2)])
}

fn parse(data: &[u8]) -> XrefDocument {
    XrefDocument::parse(data, &Limits::default()).expect("opens")
}

/// Object `num` of the file `data`.
fn value_in(data: &[u8], num: u32) -> Result<Object, SyntaxError> {
    parse(data).resolve(obj(num)).map(|v| (*v).clone())
}

/// Where `text` first starts in `data`.
fn find(data: &[u8], text: &str) -> usize {
    data.windows(text.len())
        .position(|w| w == text.as_bytes())
        .unwrap()
}

#[test]
fn compressed_objects_resolve_and_are_cached() {
    let data = usual();
    let doc = parse(&data);
    let kid = Object::Dict(crate::object::Dict(vec![(
        b"Kid".to_vec(),
        Object::Ref(obj(4)),
    )]));
    assert_eq!(*doc.resolve(obj(4)).unwrap(), string("four"));
    assert_eq!(*doc.resolve(obj(5)).unwrap(), kid);
    let six = doc.resolve(obj(6)).unwrap();
    assert_eq!(
        *six,
        Object::Array(vec![Object::Integer(1), Object::Integer(2)])
    );
    // Cached: the same value, and nothing lexed again.
    let lexed = doc.lexed();
    assert!(Arc::ptr_eq(&six, &doc.resolve(obj(6)).unwrap()));
    assert_eq!(doc.lexed(), lexed);
    // §7.5.7: a compressed object's generation is 0; any other is a reference to nothing.
    let one = ObjRef {
        num: 4,
        generation: 1,
    };
    assert_eq!(*doc.resolve(one).unwrap(), Object::Null);
    assert!(doc.recovery().is_intact());
    assert_eq!(doc.recovery().tolerances(), Tolerances::NONE);
}

/// Each slot ends where the next object starts and holds one value: two integers with no space
/// between them are two objects, white space and a comment after the value are allowed; a
/// string cut by the next offset is malformed, and so is any token after the value (a reference
/// cut after its generation, other bytes, `stream` after a dictionary, §7.5.7). The last object
/// runs to the end of the data.
#[test]
fn each_object_is_read_inside_its_slot() {
    let with = |text: &str| {
        file(
            "/Type /ObjStm /N 2 /First 8",
            text.as_bytes(),
            "null",
            &[(4, 1, 0), (5, 1, 1)],
        )
    };
    let rows = [
        ("4 0 5 2 1234", 4, Object::Integer(12)),
        ("4 0 5 2 1234", 5, Object::Integer(34)),
        ("4 0 5 4 (ab)(c)", 4, string("ab")),
        ("4 0 5 4 (ab)(c)", 5, string("c")),
        ("4 0 5 6 (ab)  (c)", 4, string("ab")),
        ("4 0 5 7 (ab)%x\n(c)", 4, string("ab")),
    ];
    for (text, num, want) in rows {
        assert_eq!(value_in(&with(text), num), Ok(want), "{text} object {num}");
    }
    let more = "object stream slot holds more than one value";
    for text in "4 0 5 4 1 0 R;4 0 5 6 (ab)xx(c);4 0 5 13 << >> stream (c)".split(';') {
        let data = with(text);
        let slot = find(&data, "4 0 5").saturating_add(8);
        assert_eq!(value_in(&data, 4), Err(bad(more, slot)), "{text}");
    }
    let got = value_in(&with("4 0 5 3 (ab)(c)"), 4);
    assert!(matches!(got, Err(SyntaxError::Malformed { .. })), "{got:?}");
}

/// The object stream's dictionary: no filter (absent, null or `[]`), `/N` and `/First`
/// non-negative integers, `/First` at most the data's length; a `/Type` other than the name
/// `ObjStm` is read alike and noted as `ObjStmType` (#1038).
#[test]
fn the_object_streams_dictionary_is_checked() {
    let data = b"4 0 (a)";
    let resolve = |dict: &str| value_in(&file(dict, data, "null", &[(4, 1, 0)]), 4);
    let ok = Ok(string("a"));
    let usual = "/Type /ObjStm /N 1 /First 4";
    let kinds = |dict: &str| {
        let doc = parse(&file(dict, data, "null", &[(4, 1, 0)]));
        let value = doc.resolve(obj(4)).map(|v| (*v).clone());
        (value, doc.recovery().tolerances())
    };
    assert_eq!(kinds(usual), (ok.clone(), Tolerances::NONE));
    // tests/objstm_type.rs checks every shape the engine table measured; these are the shapes
    // a `/Type` check could tell apart from the name `ObjStm`.
    let typed = Tolerances::of(&[Tolerance::ObjStmType]);
    for t in "|/Type /XRef|/Type (ObjStm)|/Type null|/Type 2 0 R".split('|') {
        let dict = usual.replace("/Type /ObjStm", t);
        assert_eq!(kinds(&dict), (ok.clone(), typed), "{t}");
    }
    // The other checks hold whatever `/Type` holds (S1.5 of PR #1505): with `/Type /ObjStm`,
    // none, and `/XRef`, each refusal is the same and leaves no kind noted; `/First` at the data's
    // length (7) is accepted by the `/First` check and fails at the slot, one past it (8) at
    // `/First`.
    for (head, noted) in [
        ("/Type /ObjStm ", Tolerances::NONE),
        ("", typed),
        ("/Type /XRef ", typed),
    ] {
        let usual = usual.replace("/Type /ObjStm ", head);
        for f in "/Filter null;/Filter []".split(';') {
            assert_eq!(kinds(&format!("{usual} {f}")), (ok.clone(), noted), "{f}");
        }
        let refused = |dict: &str, e: SyntaxError| {
            assert_eq!(kinds(dict), (Err(e), Tolerances::NONE), "{dict}");
        };
        for f in "/Filter /FlateDecode;/Filter [/FlateDecode];/Filter 5".split(';') {
            refused(&format!("{usual} {f}"), FILTERED);
        }
        for n in "|/N -1|/N 1.0|/N 9 0 R|/N (1)".split('|') {
            let e = bad("invalid /N in object stream", AT);
            refused(&usual.replace("/N 1", n), e);
        }
        for f in "|/First -1|/First 8|/First 4.0".split('|') {
            let e = bad("invalid /First in object stream", AT);
            refused(&usual.replace("/First 4", f), e);
        }
        // `/First` at the data's end: no pair then has room for its object.
        let e = bad("object stream offset past its data", AT);
        refused(&usual.replace("/First 4", "/First 7"), e);
        let e = bad("object stream index past /N", AT);
        refused(&usual.replace("/N 1 /First 4", "/N 0 /First 7"), e);
    }
    assert_eq!(resolve(usual), ok);
}

/// The `/N` pairs before `/First`: non-negative integers, the number in `u32`, each offset
/// inside the data and past the one before; the table is read only up to `/First`.
#[test]
fn the_offset_table_is_checked() {
    let table = Err(bad("invalid object stream offset table", AT));
    let past = Err(bad("object stream offset past its data", AT));
    let order = Err(bad("object stream offsets not increasing", AT));
    // (data, /N, /First, the result of resolving object 4, index 0)
    let rows = [
        ("4 0 (a)", 1, 4, Ok(string("a"))),
        ("4 0 (a)", 2, 4, table.clone()),
        ("4 0 5 (a)", 2, 6, table.clone()),
        ("4 (x) (a)", 1, 6, table.clone()),
        ("-4 0 (a)", 1, 5, table.clone()),
        ("4 -1 (a)", 1, 5, table.clone()),
        ("4 0.0 (a)", 1, 6, table.clone()),
        ("4294967296 0 (a)", 1, 13, table.clone()),
        ("4 3 (a)", 1, 4, past.clone()),
        ("4 0 5 0 (a)", 2, 8, order.clone()),
        ("4 1 5 0 (a)", 2, 8, order),
        // `/First` ends the table: the pair after it is not read.
        ("4 0 5 1 (a)", 2, 4, table),
    ];
    for (text, n, first, want) in rows {
        let dict = format!("/Type /ObjStm /N {n} /First {first}");
        let got = value_in(&file(&dict, text.as_bytes(), "null", &[(4, 1, 0)]), 4);
        assert_eq!(got, want, "{text} /N {n} /First {first}");
    }
    // The last byte of the data is a slot of one byte; the data's end is past it.
    let last = file(
        "/Type /ObjStm /N 1 /First 4",
        b"4 4 (a)7",
        "null",
        &[(4, 1, 0)],
    );
    assert_eq!(value_in(&last, 4), past);
    let one = file(
        "/Type /ObjStm /N 1 /First 4",
        b"4 3 (a)7",
        "null",
        &[(4, 1, 0)],
    );
    assert_eq!(value_in(&one, 4), Ok(Object::Integer(7)));
}

/// The entry against the table: the index must be below `/N` and the table's number at it must
/// be the object's; an index past 65535 is `Unsupported`.
#[test]
fn the_entry_must_match_the_table() {
    let (dict, data) = objstm(&USUAL);
    let with = |row: (u32, u32, u32)| file(&dict, &data, "null", &[row]);
    let index_past = Err(bad("object stream index past /N", AT));
    assert_eq!(value_in(&with((4, 1, 3)), 4), index_past);
    assert_eq!(value_in(&with((4, 1, 65535)), 4), index_past);
    assert_eq!(value_in(&with((4, 1, 65536)), 4), Err(WIDE));
    let mismatch = with((7, 1, 0));
    let four_at = find(&mismatch, "(four)");
    assert_eq!(
        value_in(&mismatch, 7),
        Err(bad("object stream does not hold the object", four_at))
    );
    assert_eq!(value_in(&with((5, 1, 1)), 5).map(|_| ()), Ok(()));
}

/// The object stream is the object `S 0 R` at a type 1 entry, a stream whose dictionary is an
/// object stream's.
#[test]
fn the_object_stream_is_an_in_use_stream() {
    let (dict, data) = objstm(&USUAL);
    let with = |extra: &str, rows: &[(u32, u32, u32)]| file(&dict, &data, extra, rows);
    let missing = with("null", &[(4, 9, 0)]);
    assert_eq!(
        value_in(&missing, 4),
        Err(bad("object stream not found", 0))
    );
    // Object 0 is free.
    let free = with("null", &[(4, 0, 0)]);
    assert_eq!(value_in(&free, 4), Err(bad("object stream not found", 0)));
    let not_stream = with("<< /Type /ObjStm >>", &[(4, 2, 0)]);
    let two_at = find(&not_stream, "2 0 obj");
    assert_eq!(
        value_in(&not_stream, 4),
        Err(bad("object stream is not a stream", two_at))
    );
    // The cross-reference stream, read as an object stream whatever its `/Type` (#1038), has no
    // `/N`.
    let xref = with("null", &[(4, 3, 0)]);
    let three_at = find(&xref, "3 0 obj");
    assert_eq!(
        value_in(&xref, 4),
        Err(bad("invalid /N in object stream", three_at))
    );
    let nested = Err(bad("object stream in an object stream", 0));
    assert_eq!(value_in(&with("null", &[(4, 4, 0)]), 4), nested);
    assert_eq!(value_in(&with("null", &[(4, 5, 0), (5, 1, 1)]), 4), nested);
}

/// A stream's indirect `/Length` in an object stream is read through it; an error there is the
/// stream's. An object stream's own `/Length` in an object stream is malformed (§7.5.7).
#[test]
fn lengths_are_read_through_object_streams() {
    let (dict, data) = objstm(&[(4, "3"), (5, "(x)")]);
    let rows = [(4, 1, 0), (5, 1, 1)];
    let stream = |len: &str| format!("<< /Length {len} >>\nstream\nabc\nendstream");
    let doc_data = file(&dict, &data, &stream("4 0 R"), &rows);
    let doc = parse(&doc_data);
    let Object::Stream(s) = &*doc.resolve(obj(2)).unwrap() else {
        panic!("a stream")
    };
    assert_eq!((&*doc.stream_data(s).expect("data")), b"abc");
    assert!(doc.recovery().is_intact());
    // A length that is not an integer is unusable, as an in-use one is: the body runs to the
    // first `endstream`.
    let unusable = file(&dict, &data, &stream("5 0 R"), &rows);
    let doc = parse(&unusable);
    let Object::Stream(s) = &*doc.resolve(obj(2)).unwrap() else {
        panic!("a stream")
    };
    assert_eq!((&*doc.stream_data(s).expect("data")), b"abc");
    let filtered = file(
        &format!("{dict} /Filter /FlateDecode"),
        &data,
        &stream("4 0 R"),
        &rows,
    );
    assert_eq!(value_in(&filtered, 2), Err(FILTERED));
    let own = file(
        &format!("{dict} /Length 4 0 R"),
        &data,
        "null",
        &[(4, 1, 0)],
    );
    let own_err = Err(bad("object stream /Length in an object stream", AT));
    assert_eq!(value_in(&own, 4), own_err);
}

/// The offset table is cached within `max_retained_bytes_per_document`, charged as a cached
/// object is; one that doesn't fit is read again, and a failed resolve takes back the table it
/// cached.
#[test]
fn the_table_is_cached_within_the_retained_limit() {
    let data = usual();
    let doc = parse(&data);
    let stream = doc.resolve(obj(1)).unwrap();
    let before = doc.retained_bytes();
    assert_eq!(before, retained_cost(&stream) + doc.entry_extra(obj(1)));
    let four = doc.resolve(obj(4)).unwrap();
    let table = doc.objstm_cost(1).expect("cached");
    let all = before
        .saturating_add(table)
        .saturating_add(retained_cost(&four) + doc.entry_extra(obj(4)));
    assert_eq!(doc.retained_bytes(), all);
    // The next object lexes its slot only, not the table.
    let lexed = doc.lexed();
    doc.resolve(obj(5)).unwrap();
    let slot = "<< /Kid 4 0 R >> ".len();
    assert!(doc.lexed().saturating_sub(lexed) <= slot);

    // At the limit everything is cached; one byte under, the object is not; one byte under the
    // stream and the table, the table is not and the object is: the object's record names the
    // table by one value-read event, so its entry costs less than the table's
    // (specs/core/resolve-cache.md items 1 and 2).
    let at = |limit: u64| {
        let l = Limits {
            max_retained_bytes_per_document: limit,
            ..Limits::default()
        };
        let doc = XrefDocument::parse(&data, &l).expect("opens");
        doc.resolve(obj(1)).unwrap();
        assert_eq!(*doc.resolve(obj(4)).unwrap(), string("four"));
        (doc.objstm_cost(1).is_some(), doc.retained_bytes())
    };
    assert_eq!(at(all), (true, all));
    assert_eq!(
        at(all.saturating_sub(1)),
        (true, before.saturating_add(table))
    );
    let small = before.saturating_add(table).saturating_sub(1);
    let four_cost = all - before - table;
    assert!(four_cost < table);
    assert_eq!(at(small), (false, before + four_cost));

    // Not cached: each resolve reads the table again.
    let l = Limits {
        max_retained_bytes_per_document: before,
        ..Limits::default()
    };
    let doc = XrefDocument::parse(&data, &l).expect("opens");
    doc.resolve(obj(1)).unwrap();
    doc.resolve(obj(4)).unwrap();
    let lexed = doc.lexed();
    doc.resolve(obj(5)).unwrap();
    assert!(doc.lexed().saturating_sub(lexed) > slot);

    // The table a resolve read stays cached when the object fails, as the value it is, but its
    // admission is taken back: the next compressed resolve replays its record.
    let (dict, body) = objstm(&USUAL);
    let mismatch = file(&dict, &body, "null", &[(7, 1, 0), (4, 1, 0)]);
    let doc = parse(&mismatch);
    doc.resolve(obj(1)).unwrap();
    let before = doc.retained_bytes();
    assert!(doc.resolve(obj(7)).is_err());
    assert_eq!(
        (doc.objstm_cost(1), doc.retained_bytes()),
        (Some(table), before + table)
    );
    assert!(!doc.state().is_admitted(Key::Table(1)));
    let lexed = doc.lexed();
    assert!(doc.resolve(obj(4)).is_ok());
    assert!(doc.lexed().saturating_sub(lexed) > slot);
    assert!(doc.state().is_admitted(Key::Table(1)));
}

#[derive(Debug)]
struct Plain;

impl Decryptor for Plain {
    fn decrypt_object(&self, _: ObjRef, _: &mut Object) -> Result<(), SyntaxError> {
        Ok(())
    }
}

/// In an encrypted document the object stream's data is encrypted (§7.6.2): a compressed
/// object is `Unsupported` until the decoding step of #1024, with or without a handler.
#[test]
fn an_encrypted_documents_compressed_objects_are_unsupported() {
    let (dict, data) = objstm(&USUAL);
    let trailer = "/Encrypt << /Filter /Standard >> /ID [<00> <11>]";
    let data = file_with(&dict, &data, "null", &[(4, 1, 0)], trailer);
    let Ok(Opened::Encrypted(locked)) = XrefDocument::open(&data, &Limits::default()) else {
        panic!("an encrypted document")
    };
    let doc = locked.attach(Box::new(Plain));
    assert_eq!(doc.resolve(obj(4)), Err(ENCRYPTED));
    assert!(matches!(*doc.resolve(obj(1)).unwrap(), Object::Stream(_)));
    let plain = file(&dict, b"", "null", &[]);
    assert!(XrefDocument::parse(&plain, &Limits::default()).is_ok());
}

/// The table read and the object's parse are inside the lexing budget, checked before every
/// answer: each exit at `n` lexed bytes answers at a budget of `n` and is the limit at `n − 1`.
/// A compressed object counts against `max_objects_per_job`.
#[test]
fn the_compressed_resolve_is_inside_the_document_limits() {
    let (dict, body) = objstm(&USUAL);
    let lexing = SyntaxError::LimitExceeded("bytes lexed per job");
    let cases = [
        ("opens", file(&dict, &body, "null", &[(4, 1, 0)])),
        (
            "bad table",
            file(
                "/Type /ObjStm /N 1 /First 6",
                b"4 (x) (a)",
                "null",
                &[(4, 1, 0)],
            ),
        ),
        (
            "bad slot",
            file(
                "/Type /ObjStm /N 2 /First 8",
                b"4 0 5 3 (ab)(c)",
                "null",
                &[(4, 1, 0)],
            ),
        ),
        (
            "order",
            file(
                "/Type /ObjStm /N 2 /First 8",
                b"4 1 5 0 (a)",
                "null",
                &[(4, 1, 0)],
            ),
        ),
    ];
    for (case, data) in cases {
        let doc = parse(&data);
        let want = doc.resolve(obj(4)).map(|v| (*v).clone());
        let n = doc.lexed();
        let run = |slack: usize| {
            let l = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: slack,
                ..Limits::default()
            };
            let doc = XrefDocument::parse(&data, &l).expect("opens");
            doc.resolve(obj(4)).map(|v| (*v).clone())
        };
        assert_eq!(run(n), want, "{case} at {n}");
        assert_eq!(
            run(n.saturating_sub(1)),
            Err(lexing.clone()),
            "{case} at {n} - 1"
        );
    }
    // Objects: the open's, the object stream's, then the compressed object.
    let data = file(&dict, &body, "null", &[(4, 1, 0)]);
    let count = |max: usize| {
        let l = Limits {
            max_objects_per_job: max,
            ..Limits::default()
        };
        XrefDocument::parse(&data, &l).map(|doc| doc.resolve(obj(1)).and(doc.resolve(obj(4))))
    };
    let objects = (1..1000)
        .find(|m| matches!(count(*m), Ok(Ok(_))))
        .expect("some limit opens and resolves");
    assert!(matches!(
        count(objects.saturating_sub(1)),
        Ok(Err(SyntaxError::LimitExceeded("objects per job")))
    ));
    // The compressed object is one of them: resolving only the stream fits one fewer.
    let l = Limits {
        max_objects_per_job: objects.saturating_sub(1),
        ..Limits::default()
    };
    let doc = XrefDocument::parse(&data, &l).expect("opens");
    assert!(doc.resolve(obj(1)).is_ok());
}

/// R1.1 of PR #1036: an object stream's own `/Length` in another object stream is malformed
/// whatever was resolved before; the object stream resolved first as an object reads that
/// length (it is a stream like any other there), and its table read still refuses it.
#[test]
fn an_object_streams_own_length_is_refused_in_any_order() {
    let other = "<< /Type /ObjStm /N 1 /First 4 /Length 6 >>\nstream\n5 0 10\nendstream";
    let data = file(
        "/Type /ObjStm /N 1 /First 4 /Length 5 0 R",
        b"4 0 (four)",
        other,
        &[(4, 1, 0), (5, 2, 0)],
    );
    let own = Err(bad("object stream /Length in an object stream", AT));
    assert_eq!(value_in(&data, 4), own);
    let doc = parse(&data);
    assert!(matches!(*doc.resolve(obj(1)).unwrap(), Object::Stream(_)));
    assert_eq!(*doc.resolve(obj(5)).unwrap(), Object::Integer(10));
    assert_eq!(doc.resolve(obj(4)).map(|v| (*v).clone()), own);
}

/// R1.2 of PR #1036: a failed compressed resolve takes back what it noted, records no span and
/// admits nothing, so the next resolve that reads the object stream notes its tolerances again.
/// The table it read stays cached as the value it is (specs/core/resolve-cache.md item 1), and
/// that next resolve replays its record.
#[test]
fn a_failed_compressed_resolve_keeps_no_state() {
    let (dict, body) = objstm(&USUAL);
    let data = file(
        &format!("{dict} /Foo#zz 1"),
        &body,
        "null",
        &[(7, 1, 0), (4, 1, 0)],
    );
    let fresh = parse(&data);
    fresh.resolve(obj(4)).unwrap();
    let noted = fresh.recovery().tolerances();
    assert_ne!(noted, Tolerances::NONE);
    let doc = parse(&data);
    assert!(doc.resolve(obj(7)).is_err());
    assert_eq!(doc.recovery().tolerances(), Tolerances::NONE);
    let table = doc.objstm_cost(1).expect("the table is cached");
    assert_eq!((doc.retained_bytes(), doc.read_state().1), (table, 1));
    assert!(!doc.state().is_admitted(Key::Table(1)) && doc.state().admitted_total() == 0);
    // Object 4's resolve then charges what it charges on a fresh document: the table's replay.
    let lexed = doc.lexed();
    doc.resolve(obj(4)).unwrap();
    assert_eq!(doc.recovery().tolerances(), noted);
    let opened = parse(&data).lexed();
    assert_eq!(doc.lexed() - lexed, fresh.lexed() - opened);
}

/// #1038: `ObjStmType` is noted in the table's read, so a resolve that then fails takes it back
/// (run twice, the same) while the table stays cached, and the next resolve through the cached
/// table notes it again from the table's record.
#[test]
fn the_type_kind_is_taken_back_and_replayed() {
    let (dict, body) = objstm(&USUAL);
    let data = file(
        &dict.replace("/Type /ObjStm ", ""),
        &body,
        "null",
        &[(7, 1, 0), (4, 1, 0)],
    );
    let doc = parse(&data);
    let seven = find(&data, "(four)");
    for _ in 0..2 {
        assert_eq!(
            doc.resolve(obj(7)).map(|_| ()),
            Err(bad("object stream does not hold the object", seven))
        );
        assert_eq!(doc.recovery().tolerances(), Tolerances::NONE);
        // The note is the table's: its record holds it, for a hit to replay.
        let entry = doc
            .state()
            .cached(Key::Table(1))
            .expect("the table is cached");
        let typed = Tolerances::of(&[Tolerance::ObjStmType]);
        assert!(entry.record().events().contains(&Event::Noted(typed)));
    }
    doc.resolve(obj(4)).unwrap();
    let typed = Tolerances::of(&[Tolerance::ObjStmType]);
    assert_eq!(doc.recovery().tolerances(), typed);
    // As on a fresh document, where the table is read, not replayed.
    let other = parse(&data);
    other.resolve(obj(4)).unwrap();
    assert_eq!(other.recovery().tolerances(), typed);
}

/// R1.5 of PR #1036: reading a compressed `/Length` doesn't cache the length (until #1449
/// reads it through `read(key)`); its object stream's table is read through
/// `read(key)`, so it is cached and admitted as the value it is, and the stream's record names
/// it by a value-read event (specs/core/resolve-cache.md item 1).
#[test]
fn a_length_read_caches_its_table_only() {
    let (dict, data) = objstm(&[(4, "3")]);
    let stream = "<< /Length 4 0 R >>\nstream\nabc\nendstream";
    let data = file(&dict, &data, stream, &[(4, 1, 0)]);
    let doc = parse(&data);
    let two = doc.resolve(obj(2)).unwrap();
    let table = doc.objstm_cost(1).expect("the table is cached");
    assert!(!doc.is_cached(obj(4)));
    assert_eq!(
        doc.retained_bytes(),
        retained_cost(&two) + doc.entry_extra(obj(2)) + table
    );
    let record = doc.state().cached(obj(2)).expect("cached").record().clone();
    assert!(record.events().contains(&Event::Read(Key::Table(1))));
}

/// A compressed `/Length` appends no span event (ADR 0046 point 6; specs/core/resolve-cache.md
/// item 5), so stream 9, whose length is in an object stream that object 7 lies inside, reads
/// the same after 7, with or without stream 2's length read caching the table first, as on a
/// fresh document: no production checks a span (before #1240 the length read failed as an
/// overlap once 7 was read, R1.1 of PR #1450). Each stream's data holds an early `endstream`,
/// so only the length read gives its 12 bytes (a recovered one would end at that keyword).
#[test]
fn a_length_read_checks_no_span() {
    let (dict, body) = objstm(&[(4, "12")]);
    let two = "<< /Length 4 0 R >>\nstream\nab endstream\nendstream\nendobj\n\
               9 0 obj\n<< /Length 4 0 R >>\nstream\nab endstream\nendstream";
    let rows = [(4, 1, 0), (7, IN_USE, 0), (9, IN_USE, 0)];
    let data = file(
        &format!("{dict} /Foo (7 0 obj 9 endobj)"),
        &body,
        two,
        &rows,
    );
    let read = |first: &[u32]| {
        let doc = parse(&data);
        for n in first {
            doc.resolve(obj(*n)).unwrap();
        }
        let got = doc.resolve(obj(9)).map(|v| (*v).clone());
        let kinds = doc.recovery().tolerances();
        assert!(
            !kinds.contains(Tolerance::StreamLengthRecovered),
            "{first:?}"
        );
        got
    };
    let fresh = read(&[]);
    assert!(matches!(&fresh, Ok(Object::Stream(s)) if s.data.len() == 12));
    assert_eq!(read(&[7]), fresh);
    assert_eq!(read(&[2, 7]), fresh);
}

/// R1.1 and S1.1 of PR #1477: an object stream whose offset lies inside a span the job checked
/// (stream 8, hidden in object 1's data) is refused before it is read, for each compressed
/// object in it, so each such read lexes nothing (the objects a job parses stay about one pass
/// over the file) and keeps the missed entry.
#[test]
fn an_object_stream_inside_a_checked_span_is_refused_before_its_read() {
    let (dict, body) = objstm(&[(9, "1"), (10, "2")]);
    let hidden = format!(
        "8 0 obj\n<< {dict} /Length {} >>\nstream\n{}\nendstream\nendobj\n",
        body.len(),
        String::from_utf8(body).unwrap()
    );
    let rows = [(8, IN_USE, 0), (9, 8, 0), (10, 8, 1)];
    let data = file("/Foo 1", hidden.as_bytes(), "null", &rows);
    let eight = find(&data, "8 0 obj");
    let control = parse(&data);
    assert_eq!(*control.resolve(obj(10)).unwrap(), Object::Integer(2));
    let doc = parse(&data);
    doc.resolve(obj(1)).unwrap();
    assert!(!doc.missed_entry());
    for n in [9, 10, 9] {
        let before = (doc.lexed(), doc.objects_built());
        assert_eq!(
            doc.resolve(obj(n)),
            Err(bad("indirect objects overlap", eight))
        );
        assert_eq!((doc.lexed(), doc.objects_built()), before, "{n}");
    }
    assert!(doc.missed_entry());
}

/// R2.1 of PR #1036: once a compressed resolve reads its object stream, the stream's span is
/// recorded, so an overlap of the object stream and a type 1 object inside it is found
/// whichever is read first (the later read is malformed); a failed compressed resolve records
/// nothing.
#[test]
fn an_object_inside_the_object_stream_overlaps_it_in_either_order() {
    let (dict, body) = objstm(&USUAL);
    let rows = [(4, 1, 0), (5, 1, 1), (7, IN_USE, 0), (8, 1, 0)];
    let data = file(
        &format!("{dict} /Foo (7 0 obj 9 endobj)"),
        &body,
        "null",
        &rows,
    );
    let seven = find(&data, "7 0 obj");
    let doc = parse(&data);
    assert_eq!(*doc.resolve(obj(7)).unwrap(), Object::Integer(9));
    assert_eq!(
        doc.resolve(obj(5)),
        Err(bad("indirect objects overlap", AT))
    );
    let doc = parse(&data);
    assert!(
        doc.resolve(obj(8)).is_err(),
        "8 is not the table's number at 0"
    );
    assert_eq!(*doc.resolve(obj(7)).unwrap(), Object::Integer(9));
    // 8's failed resolve left the table cached (#1238) but not the object stream's span, so a
    // compressed resolve that reads the cached table checks that span before recording it.
    assert!(doc.objstm_cost(1).is_some());
    assert_eq!(
        doc.resolve(obj(5)),
        Err(bad("indirect objects overlap", AT))
    );
    let doc = parse(&data);
    assert_eq!(*doc.resolve(obj(4)).unwrap(), string("four"));
    assert_eq!(
        doc.resolve(obj(7)),
        Err(bad("indirect objects overlap", seven))
    );
    assert_eq!(
        *doc.resolve(obj(5)).unwrap(),
        Object::Dict(crate::object::Dict(vec![(
            b"Kid".to_vec(),
            Object::Ref(obj(4))
        )]))
    );
}

/// R2.2 of PR #1036: a compressed `/Length` that is not an integer is unusable, and what its
/// read noted (the object stream's escaped name here) is taken back with the table. The stream
/// is then read by searching for `endstream`, which is its own kind (#980).
#[test]
fn an_unusable_compressed_length_notes_only_the_search() {
    let (dict, data) = objstm(&[(4, "(x)")]);
    let stream = "<< /Length 4 0 R >>\nstream\nabc\nendstream";
    let data = file(&format!("{dict} /Foo#zz 1"), &data, stream, &[(4, 1, 0)]);
    let doc = parse(&data);
    let Object::Stream(s) = &*doc.resolve(obj(2)).unwrap() else {
        panic!("a stream")
    };
    assert_eq!((&*doc.stream_data(s).expect("data")), b"abc");
    assert!(parse(&data).recovery().is_intact());
    assert_eq!(
        doc.recovery(),
        Recovery::with_tolerances(Tolerances::of(&[Tolerance::StreamLengthRecovered]))
    );
}
