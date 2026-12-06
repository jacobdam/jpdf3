//! The encrypted-document typestate and ADR 0022 point 5's `/Encrypt` and `/ID` selection (#720;
//! specs/core/security-handler.md, Encrypted open).

use std::sync::{Arc, Mutex};

use crate::error::malformed;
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

fn encrypted<'a>(data: &'a [u8]) -> EncryptedDocument<'a> {
    match XrefDocument::open(data, &Limits::default()) {
        Ok(Opened::Encrypted(doc)) => doc,
        other => panic!("not encrypted: {other:?}"),
    }
}

fn plain<'a>(data: &'a [u8]) -> XrefDocument<'a> {
    match XrefDocument::open(data, &Limits::default()) {
        Ok(Opened::Plain(doc)) => doc,
        other => panic!("not plain: {other:?}"),
    }
}

/// The value `body` parses to, as object `num` of a one-object file.
fn parsed(body: &str) -> Object {
    let (data, _) = file(&[body], &["/Size 2"]);
    let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
    Arc::unwrap_or_clone(doc.resolve(obj(1)).expect("resolves"))
}

/// ADR 0022 Enforcement 1: the encryption dictionary and the objects referenced in it resolve,
/// undecrypted; every other object, a reference in a referenced object (7), another generation
/// of an exempt number and a number with no entry is refused. `parse` still refuses the file.
#[test]
fn an_encrypted_open_resolves_only_the_dictionary_and_its_references() {
    let (data, _) = one("/ID [<0011> <2233>] /Encrypt 4 0 R");
    assert_eq!(
        XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
        Err(SyntaxError::Unsupported("encrypted documents"))
    );
    let doc = encrypted(&data);
    assert_eq!(doc.encryption_ref(), Some(obj(4)));
    assert_eq!(Object::Dict(doc.encryption().clone()), parsed(OBJECTS[3]));
    assert_eq!(doc.exempt().collect::<Vec<_>>(), [obj(4), obj(5), obj(6)]);
    assert_eq!(doc.first_id(), [0x00, 0x11]);
    assert_eq!(doc.recovery(), Recovery::default());
    for n in [4, 5, 6] {
        let body = OBJECTS.get(n - 1).copied().unwrap_or_default();
        let num = u32::try_from(n).expect("small");
        assert_eq!(*doc.resolve(obj(num)).expect("exempt"), parsed(body), "{n}");
    }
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
        assert_eq!(doc.resolve(r), Err(LOCKED), "{r:?}");
    }
    assert_eq!(
        LOCKED.to_string(),
        "not implemented: an encrypted document's object before its handler is attached"
    );
}

/// The same objects without an `/Encrypt` value open as `parse` reads them: every object, the
/// trailer and the report.
#[test]
fn a_file_without_encrypt_opens_as_parse_reads_it() {
    for trailer in ["", "/Encrypt null", "/ID [<01> <01>]", "/EncryptX 4 0 R"] {
        let (data, _) = one(trailer);
        let doc = plain(&data);
        let reference = XrefDocument::parse(&data, &Limits::default()).expect("parses");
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
/// object that resolves to a dictionary; anything else is `Malformed` at the trailer's section,
/// and a duplicate `/Encrypt` key where it decides is `Unsupported`. Each refused value has an
/// accepted neighbour.
#[test]
fn the_encryption_dictionary_is_direct_or_an_indirect_dictionary() {
    let not_a_dict = |at| Err(malformed("/Encrypt is not a dictionary", at));
    for value in [
        "9 0 R", "4 1 R", "6 0 R", "0 0 R", "true", "5", "1.5", "(x)", "/N", "[4 0 R]",
    ] {
        let (data, sections) = one(&format!("/Encrypt {value}"));
        let at = sections.first().copied().unwrap_or_default();
        assert_eq!(
            XrefDocument::open(&data, &Limits::default()).map(|_| ()),
            not_a_dict(at),
            "{value}"
        );
    }
    // Direct: the references in it, at any depth, are its exempt objects; no reference.
    let (data, _) = one("/Encrypt << /Filter /Standard /CF << /StdCF 5 0 R >> /O [6 0 R] >>");
    let doc = encrypted(&data);
    assert_eq!(doc.encryption_ref(), None);
    assert_eq!(doc.exempt().collect::<Vec<_>>(), [obj(5), obj(6)]);
    assert_eq!(doc.resolve(obj(4)), Err(LOCKED));
    assert!(doc.resolve(obj(6)).is_ok());
    let (data, _) = one("/Encrypt << >>");
    let doc = encrypted(&data);
    assert_eq!(doc.encryption(), &Dict::default());
    assert_eq!(doc.exempt().count(), 0);
    // An indirect dictionary without references: itself alone.
    let (data, _) = one("/Encrypt 3 0 R");
    assert_eq!(encrypted(&data).exempt().collect::<Vec<_>>(), [obj(3)]);
    // A duplicate key where it decides, whatever the values; one key opens.
    for keys in [
        "/Encrypt 4 0 R /Encrypt 4 0 R",
        "/Encrypt 4 0 R /Encrypt null",
        "/Encrypt null /Encrypt 4 0 R",
    ] {
        let (data, _) = one(keys);
        assert_eq!(
            XrefDocument::open(&data, &Limits::default()).map(|_| ()),
            Err(SyntaxError::Unsupported("duplicate /Encrypt key")),
            "{keys}"
        );
    }
    // A resolve error of the dictionary's object is the open's.
    let mut objects = OBJECTS;
    objects[3] = "";
    let (data, _) = file(&objects, &["/Size 8 /Root 1 0 R /Encrypt 4 0 R"]);
    assert!(matches!(
        XrefDocument::open(&data, &Limits::default()),
        Err(SyntaxError::Malformed { .. })
    ));
}

/// Shapes of the encrypt trailer's `/ID` that are no first `/ID` string, so the next trailer's
/// is read (`IdMissing`), and their accepted neighbours with the value read.
#[test]
fn an_id_that_is_not_an_array_starting_with_a_string_is_missing() {
    let missing = "<01>|[]|[1 2]|[5 0 R]|null|null /ID [<01>]|[[<01>]]|6 0 R";
    for id in missing.split('|') {
        let (data, _) = file(
            &OBJECTS,
            &[
                "/Size 8 /ID [<03> <03>]",
                &format!("/Size 8 /Root 1 0 R /ID {id} /Encrypt 4 0 R"),
            ],
        );
        let doc = encrypted(&data);
        assert_eq!(doc.first_id(), [3], "{id}");
        assert_eq!(
            doc.recovery().tolerances(),
            Tolerances::of(&[Tolerance::IdMissing]),
            "{id}"
        );
    }
    for (id, want) in [
        ("[<01>]", &[1u8][..]),
        ("[<01> 5]", &[1]),
        ("[<> <01>]", &[]),
        ("[<01>] /ID null", &[1]),
        ("[(ab) (cd)]", b"ab"),
    ] {
        let (data, _) = one(&format!("/ID {id} /Encrypt 4 0 R"));
        let doc = encrypted(&data);
        assert_eq!(doc.first_id(), want, "{id}");
        assert_eq!(doc.recovery(), Recovery::default(), "{id}");
    }
}

/// ADR 0022 point 5 over a chain, oldest trailer first: `/Encrypt` from the newest trailer with
/// the key (from an older one: `EncryptFromOlderTrailer`); the first `/ID` string from that
/// trailer, else from the newest trailer with one, else empty (`IdMissing` for both).
#[test]
fn encrypt_and_id_come_from_the_trailers_point_5_names() {
    use Tolerance::{EncryptFromOlderTrailer as Older, IdMissing as NoId};
    let e = "/Encrypt 4 0 R";
    let (id1, id2, id3) = ("/ID [<01> <01>]", "/ID [<02> <02>]", "/ID [<03> <03>]");
    let cases: [(&[String], &[u8], &[Tolerance]); 9] = [
        (&[format!("{e} {id1}")], &[1], &[]),
        (&[format!("{e} {id1}"), id2.into()], &[1], &[Older]),
        (&[id1.into(), format!("{e} {id2}")], &[2], &[]),
        (&[id1.into(), e.into(), id2.into()], &[2], &[Older, NoId]),
        (
            &[id1.into(), e.into(), "/Size 8".into()],
            &[1],
            &[Older, NoId],
        ),
        (&[id1.into(), e.into()], &[1], &[NoId]),
        (&[e.into()], &[], &[NoId]),
        (
            &[format!("{e} {id1}"), id2.into(), id3.into()],
            &[1],
            &[Older],
        ),
        // A newer lone null that decides nothing (the newest /Root is then a duplicate key) is
        // no entry, so the older value is selected (R1.3).
        (
            &[format!("{e} {id1}"), "/Encrypt null /Root 1 0 R".into()],
            &[1],
            &[Older],
        ),
    ];
    for (trailers, id, kinds) in cases {
        let mut texts: Vec<String> = trailers.iter().map(|t| format!("/Size 8 {t}")).collect();
        if let Some(newest) = texts.last_mut() {
            newest.push_str(" /Root 1 0 R");
        }
        let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
        let (data, _) = file(&OBJECTS, &texts);
        let doc = encrypted(&data);
        assert_eq!(doc.first_id(), id, "{texts:?}");
        assert_eq!(
            doc.recovery().tolerances(),
            Tolerances::of(kinds),
            "{texts:?}"
        );
        assert_eq!(doc.encryption_ref(), Some(obj(4)), "{texts:?}");
    }
    // Once selected, older trailers' /Encrypt are not read (a value that is not a dictionary,
    // a duplicate key), but their sections are: a malformed /Prev there is the answer, where
    // `parse` stops at the selecting trailer.
    for old in ["/Encrypt (x)", "/Encrypt 1 0 R /Encrypt null"] {
        let (data, _) = file(
            &OBJECTS,
            &[
                &format!("/Size 8 {old}"),
                "/Size 8 /Root 1 0 R /ID [<01> <01>] /Encrypt 4 0 R",
            ],
        );
        assert_eq!(encrypted(&data).recovery(), Recovery::default(), "{old}");
    }
    let (data, sections) = file(
        &OBJECTS,
        &[
            "/Size 8",
            "/Size 8 /Prev (x)",
            "/Size 8 /Root 1 0 R /Encrypt 4 0 R",
        ],
    );
    // The middle trailer's first /Prev, the one read, is `(x)`.
    let middle = sections.get(1).copied().unwrap_or_default();
    assert_eq!(
        XrefDocument::open(&data, &Limits::default()).map(|_| ()),
        Err(malformed("/Prev is not an integer", middle))
    );
    assert_eq!(
        XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
        Err(SyntaxError::Unsupported("encrypted documents"))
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
/// encryption dictionary too, though resolved before: the cache is emptied), once per parse;
/// a handler error fails the resolve and caches nothing. The report is kept.
#[test]
fn an_attached_handler_sees_every_parsed_object() {
    let (data, _) = file(
        &OBJECTS,
        &[
            "/Size 8 /ID [<01> <01>] /Encrypt 4 0 R",
            "/Size 8 /Root 1 0 R",
        ],
    );
    let doc = encrypted(&data);
    assert!(doc.resolve(obj(6)).is_ok());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let handler = Stars {
        exempt: doc.exempt().collect(),
        seen: Arc::clone(&seen),
        fail: false,
    };
    let doc = doc.attach(Box::new(handler));
    assert_eq!(
        *doc.resolve(obj(3)).expect("resolves"),
        parsed("<< /Title (******) >>")
    );
    assert_eq!(*doc.resolve(obj(6)).expect("resolves"), parsed("(owner)"));
    assert_eq!(*doc.resolve(obj(7)).expect("resolves"), parsed("(******)"));
    assert!(doc.resolve(obj(3)).is_ok());
    assert_eq!(
        *seen.lock().expect("not poisoned"),
        [obj(3), obj(6), obj(7)]
    );
    assert_eq!(
        doc.recovery().tolerances(),
        Tolerances::of(&[Tolerance::EncryptFromOlderTrailer])
    );

    let (data, _) = one("/ID [<01> <01>] /Encrypt 4 0 R");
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
