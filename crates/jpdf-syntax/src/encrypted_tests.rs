//! The encrypted-document typestate and ADR 0022 point 5's `/Encrypt` and `/ID` selection (#720;
//! specs/core/security-handler.md, items 8 and 9).

use std::sync::{Arc, Mutex};

use crate::error::malformed;
use crate::xref::{alloc_bytes, chain_only, retained_cost};
use crate::{
    Decryptor, Dict, EncryptedDocument, LOCKED, Limits, ObjRef, Object, Opened, Recovery,
    SyntaxError, Tolerance, Tolerances, XrefDocument,
};

fn obj(num: u32) -> ObjRef {
    ObjRef { num, generation: 0 }
}

/// Objects 1 to 7: the catalog, the page tree, an object with a string, the encryption
/// dictionary (4), which references 5 (a crypt filter, which references 7) and 6 (a string).
const OBJECTS: [&str; 7] = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [] /Count 0 >>",
    "<< /Title (secret) >>",
    "<< /Filter /Standard /V 4 /R 4 /P -4 /O 6 0 R /U (u) /CF << /StdCF 5 0 R >> /StmF /StdCF \
     /StrF /StdCF >>",
    "<< /CFM /AESV2 /Length 16 /X 7 0 R >>",
    "(owner)",
    "(nested)",
];

/// The `/ID` most fixtures carry.
const ID: &str = "/ID [<0011> <2233>]";

/// A file with `objects` (numbers 1 on) in the first section, whose trailer is the first of
/// `trailers`; each later one is the trailer of an update with no entries but object 0, oldest
/// first. The offset of each section, oldest first, is returned with it.
fn file(objects: &[&str], trailers: &[&str]) -> (Vec<u8>, Vec<usize>) {
    let mut data = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (num, body) in (1..).zip(objects) {
        offsets.push(data.len());
        data.extend(format!("{num} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let mut sections = Vec::new();
    for (n, t) in trailers.iter().enumerate() {
        let at = data.len();
        if n == 0 {
            let size = objects.len().saturating_add(1);
            data.extend(format!("xref\n0 {size}\n0000000000 65535 f\r\n").as_bytes());
            for off in &offsets {
                data.extend(format!("{off:010} 00000 n\r\n").as_bytes());
            }
        } else {
            data.extend(b"xref\n0 1\n0000000000 65535 f\r\n");
        }
        let prev = sections
            .last()
            .map(|p| format!(" /Prev {p}"))
            .unwrap_or_default();
        data.extend(format!("trailer\n<< {t}{prev} >>\n").as_bytes());
        sections.push(at);
    }
    let newest = sections.last().copied().unwrap_or_default();
    data.extend(format!("startxref\n{newest}\n%%EOF\n").as_bytes());
    (data, sections)
}

/// One revision with `OBJECTS` and `/Size 8 /Root 1 0 R` before `trailer`.
fn one(trailer: &str) -> (Vec<u8>, Vec<usize>) {
    file(&OBJECTS, &[&format!("/Size 8 /Root 1 0 R {trailer}")])
}

fn open_with(data: &[u8], limits: &Limits) -> Result<EncryptedDocument, String> {
    match XrefDocument::open(data, limits, crate::nd()) {
        Ok(Opened::Encrypted(doc)) => Ok(doc),
        other => Err(format!("{other:?}")),
    }
}

fn encrypted(data: &[u8]) -> EncryptedDocument {
    open_with(data, &Limits::default()).unwrap_or_else(|e| panic!("not encrypted: {e}"))
}

fn plain(data: &[u8]) -> XrefDocument {
    match XrefDocument::open(data, &Limits::default(), crate::nd()) {
        Ok(Opened::Plain(doc)) => doc,
        other => panic!("not plain: {other:?}"),
    }
}

fn opened(data: &[u8]) -> Result<(), SyntaxError> {
    XrefDocument::open(data, &Limits::default(), crate::nd()).map(|_| ())
}

/// The value `body` parses to, as object `num` of a one-object file.
fn parsed(body: &str) -> Object {
    let (data, _) = file(&[body], &["/Size 2"]);
    let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("parses");
    Arc::unwrap_or_clone(doc.resolve(obj(1)).expect("resolves"))
}

/// The cache's cost of `body` as parsed (no clone, which would shrink its buffers).
fn parsed_cost(body: &str) -> u64 {
    let (data, _) = file(&[body], &["/Size 2"]);
    let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("parses");
    retained_cost(&doc.resolve(obj(1)).expect("resolves"))
}

/// ADR 0022 Enforcement 1: the encryption dictionary and the objects referenced in it resolve,
/// undecrypted; every other object, a reference in a referenced object (7), another generation
/// of an exempt number and a number with no entry is refused, with nothing read. `Debug` prints
/// none of the file. `parse` still refuses the file.
#[test]
fn an_encrypted_open_resolves_only_the_dictionary_and_its_references() {
    let (data, _) = one(&format!("{ID} /Encrypt 4 0 R"));
    assert_eq!(
        XrefDocument::parse(&data, &Limits::default(), crate::nd()).map(|_| ()),
        Err(SyntaxError::Unsupported("encrypted documents"))
    );
    let doc = encrypted(&data);
    assert_eq!(doc.encryption_ref(), Some(obj(4)));
    assert_eq!(Object::Dict(doc.encryption().clone()), parsed(OBJECTS[3]));
    assert_eq!(doc.exempt().collect::<Vec<_>>(), [obj(4), obj(5), obj(6)]);
    assert_eq!(doc.first_id(), [0x00, 0x11]);
    assert_eq!(doc.recovery(), Recovery::default());
    let generation_one = ObjRef {
        num: 4,
        generation: 1,
    };
    for r in [
        obj(1),
        obj(2),
        obj(3),
        obj(7),
        obj(8),
        obj(0),
        generation_one,
    ] {
        let before = (doc.lexed(), doc.retained_bytes());
        assert_eq!(doc.resolve(r), Err(LOCKED), "{r:?}");
        assert_eq!(
            (doc.lexed(), doc.retained_bytes()),
            before,
            "{r:?} read something"
        );
    }
    for n in [4, 5, 6] {
        let body = OBJECTS.get(n - 1).copied().unwrap_or_default();
        let num = u32::try_from(n).expect("small");
        assert_eq!(*doc.resolve(obj(num)).expect("exempt"), parsed(body), "{n}");
    }
    assert_eq!(
        LOCKED.to_string(),
        "not implemented: an encrypted document's object before its handler is attached"
    );
    // S1.1: neither the document nor the open's result prints the file.
    let printed = format!("{doc:?}");
    assert_eq!(
        printed,
        "EncryptedDocument { encryption_ref: Some(ObjRef { num: 4, generation: 0 }), exempt: 3, \
         first_id_bytes: 2, .. }"
    );
    let result = format!(
        "{:?}",
        XrefDocument::open(&data, &Limits::default(), crate::nd())
    );
    assert!(
        !result.contains("secret") && !result.contains("115, 101, 99"),
        "{result}"
    );
}

/// The same objects without an `/Encrypt` value open as `parse` reads them: every object, the
/// trailer and the report.
#[test]
fn a_file_without_encrypt_opens_as_parse_reads_it() {
    for trailer in ["", "/Encrypt null", ID, "/EncryptX 4 0 R"] {
        let (data, _) = one(trailer);
        let doc = plain(&data);
        let reference =
            XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("parses");
        for n in 0..9 {
            assert_eq!(doc.resolve(obj(n)), reference.resolve(obj(n)), "{trailer}");
        }
        assert_eq!(doc.trailer(), reference.trailer(), "{trailer}");
        assert_eq!(doc.recovery(), Recovery::default(), "{trailer}");
    }
    // A lone null in the newest trailer over an older /Encrypt: plain, as `parse` reads it.
    let (data, _) = file(
        &OBJECTS,
        &[
            "/Size 8 /Encrypt 4 0 R",
            "/Size 8 /Root 1 0 R /Encrypt null",
        ],
    );
    let doc = plain(&data);
    assert_eq!(
        doc.recovery().tolerances(),
        Tolerances::of(&[Tolerance::EncryptNullOverOlder])
    );
}

/// ADR 0022 point 5's location checks: the dictionary is direct in the trailer or an indirect
/// object that is a dictionary (not a stream); anything else is `Malformed` at the trailer's
/// section, and a duplicate `/Encrypt` key where it decides is `Unsupported`. Each refused value
/// has an accepted neighbour.
#[test]
fn the_encryption_dictionary_is_direct_or_an_indirect_dictionary() {
    let not_a_dict = |at| Err(malformed("/Encrypt is not a dictionary", at));
    for value in [
        "9 0 R", "4 1 R", "6 0 R", "0 0 R", "true", "5", "1.5", "(x)", "/N", "[4 0 R]",
    ] {
        let (data, sections) = one(&format!("{ID} /Encrypt {value}"));
        let at = sections.first().copied().unwrap_or_default();
        assert_eq!(opened(&data), not_a_dict(at), "{value}");
    }
    // S1.5: a stream object whose dictionary would read as one; the same object ending with
    // `endobj`, or with no keyword after it, is a dictionary.
    for (tail, stream) in [
        ("\nstream\nx\nendstream", true),
        ("stream\r\nx\nendstream", true),
        ("", false),
        ("\n%c\nendobj", false),
        ("\nstreamx", false),
        ("\n)", false),
    ] {
        let mut objects = OBJECTS;
        let body = format!("<< /Filter /Standard /Length 1 >>{tail}");
        objects[3] = &body;
        let (data, sections) = file(
            &objects,
            &[&format!("/Size 8 /Root 1 0 R {ID} /Encrypt 4 0 R")],
        );
        let at = sections.first().copied().unwrap_or_default();
        let got = opened(&data);
        if stream {
            assert_eq!(got, not_a_dict(at), "{tail:?}");
        } else {
            assert_eq!(got, Ok(()), "{tail:?}");
        }
    }
    // Direct: the references in it, at any depth, are its exempt objects; no reference.
    let (data, _) = one(&format!(
        "{ID} /Encrypt << /Filter /Standard /CF << /StdCF 5 0 R >> /O [6 0 R] >>"
    ));
    let doc = encrypted(&data);
    assert_eq!(doc.encryption_ref(), None);
    assert_eq!(doc.exempt().collect::<Vec<_>>(), [obj(5), obj(6)]);
    assert_eq!(doc.resolve(obj(4)), Err(LOCKED));
    assert!(doc.resolve(obj(6)).is_ok());
    let (data, _) = one(&format!("{ID} /Encrypt << >>"));
    let doc = encrypted(&data);
    assert_eq!(doc.encryption(), &Dict::default());
    assert_eq!(doc.exempt().count(), 0);
    // An indirect dictionary without references: itself alone.
    let (data, _) = one(&format!("{ID} /Encrypt 3 0 R"));
    assert_eq!(encrypted(&data).exempt().collect::<Vec<_>>(), [obj(3)]);
    // A duplicate key is read by its last entry (P22, #976; before it, every duplicate where
    // it decides was `Unsupported("duplicate /Encrypt key")`): a last reference is selected,
    // whatever the first entry is, and a last null is no value, so the document is plain,
    // reporting the repeat (#1120).
    for (keys, selected) in [
        ("/Encrypt 4 0 R /Encrypt 4 0 R", Some(obj(4))),
        ("/Encrypt null /Encrypt 4 0 R", Some(obj(4))),
        ("/Encrypt 3 0 R /Encrypt 4 0 R", Some(obj(4))),
        ("/Encrypt 4 0 R /Encrypt 3 0 R", Some(obj(3))),
        ("/Encrypt 4 0 R /Encrypt null", None),
    ] {
        let (data, _) = one(&format!("{ID} {keys}"));
        match selected {
            Some(r) => assert_eq!(encrypted(&data).encryption_ref(), Some(r), "{keys}"),
            None => assert_eq!(
                plain(&data).recovery(),
                Recovery::with_tolerances(Tolerances::of(&[Tolerance::RepeatedKey])),
                "{keys}"
            ),
        }
    }
    // A resolve error of the dictionary's object is the open's.
    let mut objects = OBJECTS;
    objects[3] = "";
    let (data, _) = file(
        &objects,
        &[&format!("/Size 8 /Root 1 0 R {ID} /Encrypt 4 0 R")],
    );
    assert!(matches!(opened(&data), Err(SyntaxError::Malformed { .. })));
}

/// The `/ID` comes from the trailer the `/Encrypt` comes from: an array whose first element is
/// a direct string. Any other shape is no `/ID`, which ADR 0022 point 5 reads as empty, a
/// tolerance refused until #948 measures it (P14); each has an accepted neighbour.
#[test]
fn the_id_is_the_encrypt_trailers_first_string() {
    let refused = Err(SyntaxError::Unsupported(
        "encrypted document without a first /ID string",
    ));
    let missing = "|/ID <01>|/ID []|/ID [1 2]|/ID [5 0 R]|/ID null|/ID [<01>] /ID null|\
                   /ID [<01>] /ID 5|/ID [[<01>]]|/ID 6 0 R";
    for id in missing.split('|') {
        // Another trailer's /ID, newer or older, is not read.
        let (data, _) = file(
            &OBJECTS,
            &[
                "/Size 8 /ID [<03> <03>]",
                &format!("/Size 8 /Root 1 0 R {id} /Encrypt 4 0 R"),
            ],
        );
        assert_eq!(opened(&data), refused, "{id}");
    }
    // A repeated /ID is read by its last entry (P22, #976; before it, the first: `null /ID
    // [<01>]` was no /ID, and `[<01>] /ID null` was `<01>`) and reported (#1120).
    for (id, want, repeated) in [
        ("[<01>]", &[1u8][..], false),
        ("[<01> 5]", &[1], false),
        ("[<> <01>]", &[], false),
        ("null /ID [<01>]", &[1], true),
        ("[<02>] /ID [<01>]", &[1], true),
        ("[(ab) (cd)]", b"ab", false),
    ] {
        let (data, _) = file(
            &OBJECTS,
            &[
                "/Size 8 /ID [<03> <03>]",
                &format!("/Size 8 /Root 1 0 R /ID {id} /Encrypt 4 0 R"),
            ],
        );
        let doc = encrypted(&data);
        assert_eq!(doc.first_id(), want, "{id}");
        let kinds = if repeated {
            Tolerances::of(&[Tolerance::RepeatedKey])
        } else {
            Tolerances::NONE
        };
        assert_eq!(doc.recovery(), Recovery::with_tolerances(kinds), "{id}");
    }
}

/// ADR 0022 point 5 over a chain, oldest trailer first: the newest trailer decides (the
/// owner's ruling on #869, option 1). With no `/Encrypt` value there (no key, or a null last
/// entry) and a `/Root` reference (its last entry, P22), the document is plain, whatever older trailers hold, and the
/// report names the reading that ignored an older value. Without that `/Root`, an older value
/// is refused: the engines disagree there (P14).
#[test]
fn encrypt_comes_from_the_newest_trailer() {
    let older = Err(SyntaxError::Unsupported(
        "/Encrypt only in an older trailer",
    ));
    let e = format!("{ID} /Encrypt 4 0 R");
    let absent = Tolerances::of(&[Tolerance::EncryptAbsentOverOlder]);
    let null = Tolerances::of(&[Tolerance::EncryptNullOverOlder]);
    // `(trailers, the newest trailer's /Root, the answer)`: the tolerances of a plain
    // document, or `None` for the refusal.
    for (trailers, root, want) in [
        (
            vec![e.as_str(), "/ID [<02> <02>]"],
            "/Root 1 0 R",
            Some(absent),
        ),
        (vec![e.as_str(), "", ""], "/Root 1 0 R", Some(absent)),
        (vec!["", e.as_str(), ""], "/Root 1 0 R", Some(absent)),
        // A newer lone null between: the newest trailer still decides.
        (
            vec![e.as_str(), "/Encrypt null", ""],
            "/Root 1 0 R",
            Some(absent),
        ),
        // Older values the newest trailer's reading doesn't read: a duplicate key whose last
        // entry is a value, a value that is not a dictionary, a reference to a missing object.
        // The key is still looked up for the report, so its repeat is reported too (#1120).
        (
            vec!["/Encrypt null /Encrypt 4 0 R", ""],
            "/Root 1 0 R",
            Some(absent.with(Tolerance::RepeatedKey)),
        ),
        // A duplicate whose last entry is null is no value (P22, #976): nothing ignored, the
        // repeat reported.
        (
            vec!["/Encrypt 4 0 R /Encrypt null", ""],
            "/Root 1 0 R",
            Some(Tolerances::of(&[Tolerance::RepeatedKey])),
        ),
        (vec!["/Encrypt (x)", ""], "/Root 1 0 R", Some(absent)),
        (vec!["/Encrypt 99 0 R", ""], "/Root 1 0 R", Some(absent)),
        // A middle trailer's value that is not a dictionary (S1.1 of PR #1043; the engine
        // table's two-revision `string | absent | ref` row is `u u u`).
        (vec!["", "/Encrypt (x)", ""], "/Root 1 0 R", Some(absent)),
        // Older trailers with no value: nothing ignored, nothing reported.
        (
            vec!["/Encrypt null", ""],
            "/Root 1 0 R",
            Some(Tolerances::NONE),
        ),
        (vec![e.as_str(), "/Encrypt null"], "/Root 1 0 R", Some(null)),
        // Another key that starts with `Encrypt` is not the key (R1.2 of PR #1043): no
        // `/Encrypt` key, so the kind of a missing one.
        (
            vec![e.as_str(), ""],
            "/Root 1 0 R /EncryptX null",
            Some(absent),
        ),
        (
            vec![e.as_str(), ""],
            "/Root 1 0 R /EncryptX 4 0 R",
            Some(absent),
        ),
        (
            vec![e.as_str(), ""],
            "/Root 1 0 R /Encrypt null /EncryptX 1",
            Some(null),
        ),
        // A /Root whose last entry is a reference decides as one reference does (P22, #976;
        // before it, a duplicate /Root key decided nothing), and the repeat is reported (#1120).
        (
            vec![e.as_str(), ""],
            "/Root 1 0 R /Root 1 0 R",
            Some(absent.with(Tolerance::RepeatedKey)),
        ),
        (
            vec![e.as_str(), ""],
            "/Root null /Root 1 0 R",
            Some(absent.with(Tolerance::RepeatedKey)),
        ),
        (
            vec![e.as_str(), "/Encrypt null"],
            "/Root 1 0 R /Root 1 0 R",
            Some(null.with(Tolerance::RepeatedKey)),
        ),
        // Without a /Root reference in the newest trailer, it decides nothing.
        (vec![e.as_str(), ""], "", None),
        (vec![e.as_str(), ""], "/Root null", None),
        (vec![e.as_str(), ""], "/Root 1", None),
        (vec![e.as_str(), ""], "/Root 1 0 R /Root null", None),
        (vec![e.as_str(), ""], "/Root 1 0 R /Root 1", None),
        (vec![e.as_str(), "/Encrypt null", ""], "", None),
    ] {
        let mut texts: Vec<String> = trailers.iter().map(|t| format!("/Size 8 {t}")).collect();
        if let Some(newest) = texts.last_mut() {
            newest.push(' ');
            newest.push_str(root);
        }
        let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
        let (data, _) = file(&OBJECTS, &texts);
        let parsed = XrefDocument::parse(&data, &Limits::default(), crate::nd());
        match want {
            Some(tolerances) => {
                let doc = plain(&data);
                assert_eq!(doc.recovery().tolerances(), tolerances, "{texts:?}");
                let reference = parsed.expect("parses");
                assert_eq!(reference.recovery().tolerances(), tolerances, "{texts:?}");
                for n in 0..9 {
                    assert_eq!(doc.resolve(obj(n)), reference.resolve(obj(n)), "{texts:?}");
                }
            }
            None => {
                assert_eq!(opened(&data), older, "{texts:?}");
                assert_eq!(
                    parsed.map(|_| ()),
                    Err(SyntaxError::Unsupported("encrypted documents")),
                    "{texts:?}"
                );
            }
        }
    }
    // The nearest misses: in the newest trailer, over older trailers with their own /ID and
    // /Encrypt values (not read: a value that is not a dictionary, a duplicate key).
    for old in [
        "/ID [<01> <01>]",
        "/Encrypt (x)",
        "/Encrypt 1 0 R /Encrypt null",
    ] {
        let (data, _) = file(
            &OBJECTS,
            &[
                &format!("/Size 8 {old}"),
                "/Size 8 /ID [<02> <02>]",
                &format!("/Size 8 /Root 1 0 R {e}"),
            ],
        );
        let doc = encrypted(&data);
        assert_eq!(doc.first_id(), [0x00, 0x11], "{old}");
        assert_eq!(doc.recovery(), Recovery::default(), "{old}");
    }
    // A value next to another key that starts with `Encrypt` is one `/Encrypt` key, so the
    // value is selected, not refused as a duplicate (R1.2 of PR #1043).
    let (data, _) = file(&OBJECTS, &[&format!("/Size 8 /Root 1 0 R {e} /EncryptX 1")]);
    let doc = encrypted(&data);
    assert_eq!(doc.first_id(), [0x00, 0x11]);
    // Older sections are still read: a malformed /Prev there is the chain read's answer, where
    // `parse` stops at the selecting trailer. The oldest trailer's one /Prev is `(x)`. Since
    // #1032 that answer starts the rebuild, whose scan refuses the newest trailer's `/Encrypt`
    // value (a rebuilt document is never decrypted, specs/core/rebuild.md item 5). (Before #976
    // the middle trailer's `/Prev (x)` before the file's own /Prev was the one read; P22 reads
    // the last: the next case.)
    let (data, sections) = file(
        &OBJECTS,
        &[
            "/Size 8 /Prev (x)",
            "/Size 8",
            &format!("/Size 8 /Root 1 0 R {e}"),
        ],
    );
    let oldest = sections.first().copied().unwrap_or_default();
    assert_eq!(
        chain_only(&data, &Limits::default(), true).0,
        Err(malformed("/Prev is not an integer", oldest))
    );
    assert_eq!(
        opened(&data),
        Err(SyntaxError::Unsupported("encrypted documents"))
    );
    let (data, _) = file(
        &OBJECTS,
        &[
            "/Size 8",
            "/Size 8 /Prev (x)",
            &format!("/Size 8 /Root 1 0 R {e}"),
        ],
    );
    assert_eq!(encrypted(&data).first_id(), [0x00, 0x11]);
    assert_eq!(
        XrefDocument::parse(&data, &Limits::default(), crate::nd()).map(|_| ()),
        Err(SyntaxError::Unsupported("encrypted documents"))
    );
}

/// S1.2: the dictionary, the `/ID` string and the exempt set are charged to
/// `max_retained_bytes_per_document` while the document is locked: the exact cost opens, one
/// byte less is the limit, whether or not the cache holds the dictionary; a direct dictionary
/// is charged too. Each term is pinned (R2.1, S3.3): the dictionary's cache cost (charged once,
/// by the cache or the open), the `/ID` string's allocation (32 bytes for 2 bytes, glibc's
/// least chunk; more for 100) and 64 per exempt entry. S3.2: with room for the `/ID` and the
/// exempt set but not the dictionary, an indirect one the cache declines is still charged.
/// #971: each row's dictionary cost, `/ID` cost and total are literal numbers, so a miscount in
/// `retained_cost` or `alloc_bytes` fails here too, not only in their own tests. By hand, the
/// 432 of `<< /Filter /Standard >>`: the entry overhead (64), the `Arc` of a 32-byte `Object`
/// and its two counters (48 bytes, a 64-byte chunk), the entry buffer of 4 entries of 56 bytes
/// (224 bytes, a 240-byte chunk) and the two 32-byte chunks of `Filter` and `Standard`; the 144
/// of the 100-byte `/ID`, the lexer's 128-byte buffer as a 144-byte chunk; the 512 of the same
/// dictionary with a 17-byte `/O`: 80 more, the 32-byte chunk of `O` and the 48-byte chunk of
/// the string's 32-byte buffer (by its length, 17 bytes, it would be a 32-byte chunk, S1.5 of
/// PR #1319).
#[test]
fn the_locked_documents_data_is_retained_bytes() {
    // The dictionary and total costs are those of a 64-bit layout; elsewhere the measured costs
    // are checked against the open and the limit (S1.4 of PR #1319). The `/ID` costs hold on
    // every layout.
    let layout64 = cfg!(target_pointer_width = "64");
    if layout64 {
        assert_eq!(size_of::<Object>(), 32);
        assert_eq!(size_of::<(Vec<u8>, Object)>(), 56);
    }
    let direct = "<< /Filter /Standard /CF << /StdCF 5 0 R >> >>";
    let long = "ab".repeat(100);
    let long_id = format!("/ID [<{long}> <00>]");
    let short_o = format!("<< /Filter /Standard /O <{}> >>", "ab".repeat(17));
    // (trailer, dictionary, its cost, the /ID's hex, its cost, exempt entries, total)
    for (trailer, dict, dict_cost, id_hex, id_cost, exempt, total) in [
        (
            format!("{ID} /Encrypt 4 0 R"),
            OBJECTS[3],
            1728,
            "0011",
            32,
            3,
            1952,
        ),
        (
            format!("{ID} /Encrypt {direct}"),
            direct,
            736,
            "0011",
            32,
            1,
            832,
        ),
        (
            format!("{ID} /Encrypt << /O [5 0 R 6 0 R 7 0 R] >>"),
            "<< /O [5 0 R 6 0 R 7 0 R] >>",
            544,
            "0011",
            32,
            3,
            768,
        ),
        (
            format!("{long_id} /Encrypt << /Filter /Standard >>"),
            "<< /Filter /Standard >>",
            432,
            &long,
            144,
            0,
            576,
        ),
        (
            format!("{long_id} /Encrypt 4 0 R"),
            OBJECTS[3],
            1728,
            &long,
            144,
            3,
            2064,
        ),
        (
            format!("{ID} /Encrypt {short_o}"),
            &short_o,
            512,
            "0011",
            32,
            0,
            544,
        ),
    ] {
        let (data, _) = one(&trailer);
        let locked = encrypted(&data);
        let cost = locked.retained_bytes();
        // A cached dictionary (4 0 R) is charged as its cache entry, whose record and `Arc`
        // cost more than the value (specs/core/resolve-cache.md item 2); a direct one has none.
        let extra = locked.entry_extra(obj(4));
        assert_eq!(extra > 0, trailer.ends_with("4 0 R"), "{trailer}");
        let (dict_measured, id_measured) = (parsed_cost(dict), string_cost(id_hex));
        assert_eq!(dict_cost + id_cost + 64 * exempt, total, "{trailer}");
        assert_eq!(
            cost,
            dict_measured + extra + id_measured + 64 * exempt,
            "{trailer}"
        );
        // The lexer's byte buffer grows the same way on every layout (S2.1 of PR #1319).
        assert_eq!(id_measured, id_cost, "{trailer}");
        if layout64 {
            assert_eq!(
                (dict_measured, cost - extra),
                (dict_cost, total),
                "{trailer}"
            );
        }
        let with = |max_retained_bytes_per_document| Limits {
            max_retained_bytes_per_document,
            ..Limits::default()
        };
        let doc = open_with(&data, &with(cost)).expect("at the limit");
        assert_eq!(doc.retained_bytes(), cost, "{trailer}");
        // S4.1: one byte below the dictionary's own cost, where the cache declines it, an
        // uncached dictionary is still charged in full.
        let declined = dict_measured - 1;
        for max in [cost - 1, declined, id_measured + 64 * exempt, 0] {
            assert_eq!(
                XrefDocument::open(&data, &with(max), crate::nd()).map(|_| ()),
                Err(SyntaxError::LimitExceeded("retained bytes")),
                "{trailer}: {max}"
            );
        }
    }
}

/// The allocation the open charges for a first `/ID` string written as `<hex>`: glibc's chunk
/// for the capacity the lexer gives it.
fn string_cost(hex: &str) -> u64 {
    let (data, _) = file(&[&format!("<{hex}>")], &["/Size 2"]);
    let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("parses");
    match &*doc.resolve(obj(1)).expect("resolves") {
        Object::String(s) => alloc_bytes(u64::try_from(s.capacity()).expect("small")),
        other => panic!("not a string: {other:?}"),
    }
}

/// R2.2, R3.1, S4.2: the stream check (since #796, the resolve itself, which reads the token
/// after the dictionary and a stream's body) is read under the document's lexing budget, and a
/// limit there is the open's. With `stream` after the dictionary, the least slack that reads
/// the object refuses it as no dictionary; with `endobj`, it opens the document; one byte less
/// is the budget's error either way. That slack is the bytes a same-length twin (`/Encrypu`)
/// lexes in `parse` and a plain resolve of object 4, so a check under a budget of its own, or
/// charged only for a stream, fails.
#[test]
fn the_stream_check_passes_the_lexing_limit_through() {
    let with = |lex_budget_slack| Limits {
        lex_budget_factor: 0,
        lex_budget_slack,
        ..Limits::default()
    };
    let spent = Err(SyntaxError::LimitExceeded("bytes lexed per job"));
    for (tail, stream) in [("\nstream\nx\nendstream", true), ("", false)] {
        let mut objects = OBJECTS;
        let body = format!("<< /Filter /Standard >>{tail}");
        objects[3] = &body;
        let trailer = format!("/Size 8 /Root 1 0 R {ID} /Encrypt 4 0 R");
        let (data, sections) = file(&objects, &[&trailer]);
        let twin = String::from_utf8(data.clone())
            .expect("ascii")
            .replace("/Encrypt 4 0 R", "/Encrypu 4 0 R");
        let doc =
            XrefDocument::parse(twin.as_bytes(), &Limits::default(), crate::nd()).expect("parses");
        assert!(doc.resolve(obj(4)).is_ok());
        let n = doc.read_state().0;
        let at = sections.first().copied().unwrap_or_default();
        let opened = XrefDocument::open(&data, &with(n), crate::nd());
        if stream {
            let want = Err(malformed("/Encrypt is not a dictionary", at));
            assert_eq!(opened.map(|_| ()), want, "{tail:?}");
        } else {
            assert!(matches!(opened, Ok(Opened::Encrypted(_))), "{tail:?}");
        }
        assert_eq!(
            XrefDocument::open(&data, &with(n - 1), crate::nd()).map(|_| ()),
            spent,
            "{tail:?}"
        );
    }
}

/// S1.10: the dictionary's resolve shares the document's budgets with the chain read: the
/// smallest `max_objects_per_job` that opens the file is the one `parse` of the same file
/// with the key renamed needs plus the dictionary's objects (`<< /Filter /Standard >>`: the
/// dictionary and its value, 2), and one less is the limit.
#[test]
fn the_dictionarys_resolve_counts_against_the_documents_objects() {
    let objects = ["<< /Type /Catalog >>", "<< /Filter /Standard >>"];
    let with = |n| Limits {
        max_objects_per_job: n,
        ..Limits::default()
    };
    let least = |data: &[u8], parse: bool| {
        (1..100).find(|n| {
            if parse {
                XrefDocument::parse(data, &with(*n), crate::nd()).is_ok()
            } else {
                XrefDocument::open(data, &with(*n), crate::nd()).is_ok()
            }
        })
    };
    let (locked, _) = file(
        &objects,
        &[&format!("/Size 3 /Root 1 0 R {ID} /Encrypt 2 0 R")],
    );
    let n = least(&locked, false).expect("opens");
    // The same file with the key renamed, so nothing selects or resolves the dictionary; the
    // trailer is after every offset, so they all still hold.
    let bare = String::from_utf8(locked.clone())
        .expect("ascii")
        .replace("/Encrypt 2 0 R", "/EncryptX 2 0 R");
    let base = least(bare.as_bytes(), true).expect("parses");
    assert_eq!(n, base + 2, "{n} {base}");
    assert_eq!(
        XrefDocument::open(&locked, &with(n - 1), crate::nd()).map(|_| ()),
        Err(SyntaxError::LimitExceeded("objects per job"))
    );
}

/// A test handler: records each object it is given and replaces every string of an object that
/// is not exempt with `*` bytes of its length; `fail` makes it fail instead.
#[derive(Debug)]
struct Stars {
    exempt: Vec<ObjRef>,
    seen: Arc<Mutex<Vec<ObjRef>>>,
    fail: bool,
}

fn stars(o: &mut Object) {
    match o {
        Object::String(s) => s.fill(b'*'),
        Object::Array(items) => items.iter_mut().for_each(stars),
        Object::Dict(d) => d.0.iter_mut().for_each(|(_, v)| stars(v)),
        _ => {}
    }
}

impl Decryptor for Stars {
    fn decrypt_object(&self, r: ObjRef, object: &mut Object) -> Result<(), SyntaxError> {
        self.seen.lock().expect("not poisoned").push(r);
        if self.fail {
            return Err(SyntaxError::LimitExceeded("test"));
        }
        if !self.exempt.contains(&r) {
            stars(object);
        }
        Ok(())
    }
}

/// ADR 0022 point 7's seam: once attached, every object parsed goes through the handler (the
/// encryption dictionary and an exempt object resolved before, too: the cache is emptied), once
/// per parse; a handler error fails the resolve and caches nothing.
#[test]
fn an_attached_handler_sees_every_parsed_object() {
    let (data, _) = one(&format!("{ID} /Encrypt 4 0 R"));
    let doc = encrypted(&data);
    assert!(doc.resolve(obj(6)).is_ok());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let handler = Stars {
        exempt: doc.exempt().collect(),
        seen: Arc::clone(&seen),
        fail: false,
    };
    let doc = doc.attach(Box::new(handler));
    assert_eq!(doc.retained_bytes(), 0);
    assert_eq!(
        *doc.resolve(obj(3)).expect("resolves"),
        parsed("<< /Title (******) >>")
    );
    assert_eq!(*doc.resolve(obj(4)).expect("resolves"), parsed(OBJECTS[3]));
    assert_eq!(*doc.resolve(obj(6)).expect("resolves"), parsed("(owner)"));
    assert_eq!(*doc.resolve(obj(7)).expect("resolves"), parsed("(******)"));
    assert!(doc.resolve(obj(3)).is_ok());
    assert!(doc.resolve(obj(4)).is_ok());
    assert_eq!(
        *seen.lock().expect("not poisoned"),
        [obj(3), obj(4), obj(6), obj(7)]
    );

    let seen = Arc::new(Mutex::new(Vec::new()));
    let handler = Stars {
        exempt: Vec::new(),
        seen: Arc::clone(&seen),
        fail: true,
    };
    let doc = encrypted(&data).attach(Box::new(handler));
    for _ in 0..2 {
        assert_eq!(doc.resolve(obj(3)), Err(SyntaxError::LimitExceeded("test")));
    }
    assert_eq!(*seen.lock().expect("not poisoned"), [obj(3), obj(3)]);
    assert_eq!(doc.retained_bytes(), 0);
    // A free or missing object is null without a parse, so the handler isn't called.
    assert_eq!(*doc.resolve(obj(9)).expect("null"), Object::Null);
    assert_eq!(seen.lock().expect("not poisoned").len(), 2);
}

/// #796 R1.2: a stream's indirect `/Length` is a parsed object too, so the handler sees it
/// (after the stream's own dictionary is parsed, before the stream is), and a handler error
/// there fails the stream's resolve.
#[test]
fn the_handler_sees_a_streams_indirect_length() {
    let mut objects = OBJECTS;
    objects[2] = "<< /Length 8 0 R >>\nstream\nabc\nendstream";
    let mut objects = objects.to_vec();
    objects.push("3");
    let (data, _) = file(
        &objects,
        &[&format!("/Size 9 /Root 1 0 R {ID} /Encrypt 4 0 R")],
    );
    for fail in [false, true] {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let doc = encrypted(&data);
        let handler = Stars {
            exempt: doc.exempt().collect(),
            seen: Arc::clone(&seen),
            fail,
        };
        let doc = doc.attach(Box::new(handler));
        let got = doc
            .resolve(obj(3))
            .map(|o| o.as_stream().map(|s| s.data.len()));
        if fail {
            assert_eq!(got, Err(SyntaxError::LimitExceeded("test")));
            assert_eq!(*seen.lock().expect("not poisoned"), [obj(8)]);
            assert_eq!(doc.retained_bytes(), 0);
        } else {
            assert_eq!(got, Ok(Some(3)));
            assert_eq!(*seen.lock().expect("not poisoned"), [obj(8), obj(3)]);
        }
    }
}

/// #1032 (R1.2 of PR #1139): once `open` has selected an `/Encrypt` value, a `Malformed` older
/// section is refused as `parse` refuses the value, not rebuilt: here the section and its
/// trailer are inside a string object, so the scan finds no trailer and would open the file as
/// plain with catalog 1. Near miss: without `/Encrypt` the same file is rebuilt.
#[test]
fn a_selected_encrypt_is_never_rebuilt_away() {
    let build = |encrypt: &str| {
        let mut data =
            b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n5 0 obj (\n".to_vec();
        let at = data.len();
        data.extend(b"xref\n0 1\n0000000000 65535 f\r\n");
        data.extend(format!("trailer\n<< /Size 1 /Root 1 0 R {encrypt}/Prev [1] >>\n").as_bytes());
        data.extend(format!(") endobj\nstartxref\n{at}\n%%EOF\n").as_bytes());
        (data, at)
    };
    let (data, at) = build("/Encrypt 9 0 R ");
    assert_eq!(
        chain_only(&data, &Limits::default(), true).0,
        Err(malformed("/Prev is not an integer", at))
    );
    let refused = Err(SyntaxError::Unsupported("encrypted documents"));
    assert_eq!(opened(&data), refused);
    assert_eq!(
        XrefDocument::parse(&data, &Limits::default(), crate::nd()).map(|_| ()),
        refused
    );
    let (plain, _) = build("");
    let doc = XrefDocument::parse(&plain, &Limits::default(), crate::nd()).expect("rebuilt");
    assert_eq!(
        doc.recovery().rebuild(),
        Some(crate::RebuildCause::BadSection)
    );
    assert_eq!(opened(&plain), Ok(()));
}

/// An encrypted view that missed an entry is never rebuilt (specs/core/rebuild.md item 1): the
/// scan's view would drop its `/Encrypt`, so `rebuild_used_entry` refuses it.
#[test]
fn an_encrypted_view_is_never_rebuilt_for_a_used_entry() {
    let (mut data, _) = one(&format!("{ID} /Encrypt 4 0 R"));
    let at = data
        .windows(7)
        .position(|w| w == b"3 0 obj")
        .expect("object 3");
    data[at] = b'9';
    let handler = Stars {
        exempt: Vec::new(),
        seen: Arc::new(Mutex::new(Vec::new())),
        fail: false,
    };
    let doc = encrypted(&data).attach(Box::new(handler));
    assert_eq!(
        doc.resolve(obj(3)).map(|_| ()),
        Err(malformed("object header does not match xref", at))
    );
    assert!(doc.missed_entry());
    assert_eq!(
        doc.rebuild_used_entry().map(|_| ()),
        Err(SyntaxError::Unsupported("encrypted documents"))
    );
}
