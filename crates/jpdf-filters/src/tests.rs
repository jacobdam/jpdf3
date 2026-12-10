//! The pipeline's tests (specs/core/filters.md, Tests): the chain read from the dictionary, each
//! decoder's accepted and refused inputs, and every limit at its boundary and one past it.

use std::borrow::Cow;

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_mem::Gauge;
use jpdf_syntax::{Dict, ObjRef, Object, Tolerance, Tolerances};
use jpdf_traits::{BackendError, DecodeLimits, Decoded as Inflated, FlateFormat, Inflate, Limits};

use crate::{ALL_FILTERS, Chain, DecodeBudget, Decoded, Filter, FilterError, MAX_FILTERS, chain};

/// The `Inflate` of the tests that run no FlateDecode stage: every call is `Unsupported`.
pub(crate) struct NoFlate;

impl Inflate for NoFlate {
    fn inflate(
        &self,
        _: &[u8],
        _: FlateFormat,
        _: &DecodeLimits,
    ) -> Result<Inflated<Vec<u8>>, BackendError> {
        Err(BackendError::Unsupported("no Inflate in this test"))
    }
}

pub(crate) fn name(n: &str) -> Object {
    Object::Name(n.as_bytes().to_vec())
}

pub(crate) fn names(list: &str) -> Object {
    Object::Array(list.split_whitespace().map(name).collect())
}

pub(crate) fn dict(entries: Vec<(&str, Object)>) -> Dict {
    Dict(
        entries
            .into_iter()
            .map(|(k, v)| (k.as_bytes().to_vec(), v))
            .collect(),
    )
}

pub(crate) fn reference() -> Object {
    Object::Ref(ObjRef {
        num: 5,
        generation: 0,
    })
}

fn parms(key: &str) -> Object {
    Object::Dict(dict(vec![(key, Object::Integer(1))]))
}

pub(crate) fn malformed(what: &'static str, offset: usize) -> FilterError {
    FilterError::Malformed { what, offset }
}

/// The filters of `d`'s chain, or its error.
fn filters(d: &Dict) -> Result<Vec<Filter>, FilterError> {
    Ok(chain(d)?.stages().iter().map(|s| s.filter).collect())
}

/// The first key of each stage's parameters (`-` for none).
fn parm_keys(d: &Dict) -> Result<Vec<String>, FilterError> {
    Ok(chain(d)?
        .stages()
        .iter()
        .map(|s| match s.parms.and_then(|p| p.0.first()) {
            Some((k, _)) => String::from_utf8_lossy(k).into_owned(),
            None => "-".to_owned(),
        })
        .collect())
}

/// `input` through one filter with `limits` and a fresh budget: the output and what the budget
/// has left.
pub(crate) fn run(
    filter: &str,
    input: &[u8],
    limits: &Limits,
) -> Result<(Vec<u8>, u64), FilterError> {
    let d = dict(vec![("Filter", name(filter))]);
    let mut budget = DecodeBudget::new(limits);
    let out = crate::decode(&chain(&d)?, input, limits, &mut budget, &NoFlate)?;
    Ok((out.data.into_owned(), budget.remaining()))
}

pub(crate) fn decode(filter: &str, input: &[u8]) -> Result<Vec<u8>, FilterError> {
    Ok(run(filter, input, &Limits::default())?.0)
}

pub(crate) fn limits(per_stream: usize, per_document: u64) -> Limits {
    Limits {
        max_decoded_bytes_per_stream: per_stream,
        max_decoded_bytes_per_job: per_document,
        ..Limits::default()
    }
}

// ---- The chain (item 1) ----

#[test]
fn every_standard_filter_is_read_by_its_full_name_only() {
    for f in ALL_FILTERS {
        assert_eq!(Filter::from_name(f.name().as_bytes()), Some(f), "{f:?}");
        assert_eq!(
            Filter::from_name(f.name().to_lowercase().as_bytes()),
            None,
            "{f:?}"
        );
    }
    // Table 92's inline-image abbreviations are not stream filter names (§8.9.7); five are
    // read as a tolerance (#985), the image filters' two are not.
    for abbreviation in "AHx A85 LZW Fl RL CCF DCT".split_whitespace() {
        assert_eq!(Filter::from_name(abbreviation.as_bytes()), None);
    }
    use Filter::{Ascii85, AsciiHex, Flate, Lzw, RunLength};
    let short = [AsciiHex, Ascii85, Lzw, Flate, RunLength];
    for (abbreviation, f) in "AHx A85 LZW Fl RL".split_whitespace().zip(short) {
        assert_eq!(Filter::from_abbreviation(abbreviation.as_bytes()), Some(f));
    }
    for near in "CCF DCT ahx AHX A85Decode Lzw FL rl ASCIIHexDecode".split_whitespace() {
        assert_eq!(Filter::from_abbreviation(near.as_bytes()), None, "{near}");
    }
    let image: Vec<Filter> = ALL_FILTERS.into_iter().filter(|f| f.is_image()).collect();
    assert_eq!(
        image,
        [Filter::CcittFax, Filter::Jbig2, Filter::Dct, Filter::Jpx]
    );
}

/// A dictionary whose `/Filter` is `f`.
fn fd(f: Object) -> Dict {
    dict(vec![("Filter", f)])
}

/// A dictionary with the named filters and `/DecodeParms` `p`.
fn pd(filters: &str, p: Object) -> Dict {
    dict(vec![("Filter", names(filters)), ("DecodeParms", p)])
}

fn arr(items: &[Object]) -> Object {
    Object::Array(items.to_vec())
}

#[test]
fn filter_entry_shapes() {
    use Filter::{Ascii85, AsciiHex, Flate, RunLength};
    let (not_name, unknown) = (
        Err(malformed("/Filter entry is not a name", 0)),
        Err(malformed("unknown filter name", 0)),
    );
    let indirect = Err(FilterError::Unsupported("indirect /Filter"));
    let crypt = Err(malformed("Crypt is not the first filter", 0));
    let external = Err(FilterError::Unsupported(
        "stream data in an external file (/F)",
    ));
    let three = names("ASCII85Decode RunLengthDecode ASCIIHexDecode");
    let cases: Vec<(Dict, Result<Vec<Filter>, FilterError>)> = vec![
        (dict(vec![]), Ok(vec![])),
        (fd(Object::Null), Ok(vec![])),
        (fd(names("")), Ok(vec![])),
        (fd(name("FlateDecode")), Ok(vec![Flate])),
        (fd(three), Ok(vec![Ascii85, RunLength, AsciiHex])),
        (fd(name("AHx")), Ok(vec![AsciiHex])),
        (
            fd(names("Fl ASCIIHexDecode RL")),
            Ok(vec![Flate, AsciiHex, RunLength]),
        ),
        (fd(name("CCF")), unknown.clone()),
        (fd(name("ahx")), unknown.clone()),
        (fd(names("ASCIIHexDecode Bogus")), unknown),
        (fd(Object::Integer(1)), not_name.clone()),
        (
            fd(arr(&[name("ASCIIHexDecode"), Object::Null])),
            not_name.clone(),
        ),
        (fd(Object::String(b"FlateDecode".to_vec())), not_name),
        (fd(reference()), indirect.clone()),
        (fd(arr(&[reference()])), indirect),
        // External stream data is never read; `/F null` is no entry (§7.3.7).
        (
            dict(vec![("F", name("x")), ("Filter", name("FlateDecode"))]),
            external.clone(),
        ),
        (
            dict(vec![("F", Object::Null), ("Filter", name("FlateDecode"))]),
            Ok(vec![Flate]),
        ),
        // A repeated key reads as the dictionary rebuilt from `Dict::get`'s answer (P22): its
        // last entry, none when that is null (#976; before it, the first entry, so these four
        // read the other way).
        (
            dict(vec![
                ("F", Object::Null),
                ("F", name("x")),
                ("Filter", name("FlateDecode")),
            ]),
            external.clone(),
        ),
        (
            dict(vec![
                ("F", name("x")),
                ("F", Object::Null),
                ("Filter", name("FlateDecode")),
            ]),
            Ok(vec![Flate]),
        ),
        (
            dict(vec![
                ("Filter", Object::Null),
                ("Filter", name("FlateDecode")),
            ]),
            Ok(vec![Flate]),
        ),
        (
            dict(vec![
                ("Filter", name("FlateDecode")),
                ("Filter", Object::Null),
            ]),
            Ok(vec![]),
        ),
        // Crypt comes first or not at all (§7.4.10).
        (
            fd(names("Crypt ASCIIHexDecode")),
            Ok(vec![Filter::Crypt, AsciiHex]),
        ),
        (fd(names("ASCIIHexDecode Crypt")), crypt.clone()),
        (fd(names("DCTDecode Crypt")), crypt.clone()),
        // Refused when read, before a later element's error.
        (
            fd(arr(&[name("ASCIIHexDecode"), name("Crypt"), reference()])),
            crypt,
        ),
    ];
    for (d, expected) in &cases {
        assert_eq!(filters(d), *expected, "{d:?}");
    }
}

#[test]
fn chain_length_at_the_bound_and_one_past() {
    assert_eq!(MAX_FILTERS, 16);
    let at = vec!["RunLengthDecode"; 16].join(" ");
    assert_eq!(filters(&fd(names(&at))).map(|f| f.len()), Ok(16));
    let past = fd(names(&format!("{at} RunLengthDecode")));
    assert_eq!(
        filters(&past),
        Err(FilterError::LimitExceeded("filters per stream"))
    );
}

#[test]
fn decode_parms_shapes() {
    let two = "ASCIIHexDecode RunLengthDecode";
    let one = "ASCIIHexDecode";
    let keys = |k: &str| Ok(k.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
    let several = Err(malformed(
        "one /DecodeParms dictionary for several filters",
        0,
    ));
    let length = Err(malformed("/DecodeParms length differs from /Filter's", 0));
    let indirect = Err(FilterError::Unsupported("indirect /DecodeParms"));
    let single = Err(malformed("/DecodeParms array for a single /Filter name", 0));
    let null = || Object::Null;
    let cases: Vec<(Dict, Result<Vec<String>, FilterError>)> = vec![
        (fd(names(two)), keys("- -")),
        (pd(two, null()), keys("- -")),
        (
            dict(vec![("Filter", name(one)), ("DecodeParms", parms("A"))]),
            keys("A"),
        ),
        (pd(one, parms("A")), keys("A")),
        // Table 5: a single filter name takes its dictionary, not an array.
        (pd(one, arr(&[parms("A")])), keys("A")),
        (
            dict(vec![
                ("Filter", name(one)),
                ("DecodeParms", arr(&[parms("A")])),
            ]),
            single.clone(),
        ),
        (
            dict(vec![
                ("Filter", name(one)),
                ("DecodeParms", null()),
                ("DecodeParms", null()),
            ]),
            keys("-"),
        ),
        // A repeated /DecodeParms is read by its last entry (P22, #976; before it, the first).
        (
            dict(vec![
                ("Filter", name(one)),
                ("DecodeParms", null()),
                ("DecodeParms", parms("A")),
            ]),
            keys("A"),
        ),
        (
            dict(vec![
                ("Filter", name(one)),
                ("DecodeParms", parms("A")),
                ("DecodeParms", null()),
            ]),
            keys("-"),
        ),
        (pd(two, parms("A")), several),
        (pd(two, arr(&[null(), parms("B")])), keys("- B")),
        (pd(two, arr(&[parms("A"), null()])), keys("A -")),
        (pd(two, arr(&[parms("A")])), length.clone()),
        (pd(one, arr(&[null(), null()])), length.clone()),
        (pd(two, arr(&[null(), null(), null()])), length),
        (pd(one, reference()), indirect.clone()),
        (pd(two, arr(&[null(), reference()])), indirect.clone()),
        (
            dict(vec![
                ("Filter", name(one)),
                ("DecodeParms", arr(&[reference()])),
            ]),
            indirect,
        ),
        (
            dict(vec![
                ("Filter", name(one)),
                ("DecodeParms", arr(&[null(), parms("A")])),
            ]),
            single.clone(),
        ),
        // With no filter, /DecodeParms is not read.
        (dict(vec![("DecodeParms", Object::Integer(1))]), keys("")),
        (pd("", parms("A")), keys("")),
    ];
    for (d, expected) in &cases {
        assert_eq!(parm_keys(d), *expected, "{d:?}");
        assert_eq!(
            chain(d).map(|c| c.tolerances()),
            expected
                .as_ref()
                .map(|_| Tolerances::NONE)
                .map_err(Clone::clone),
            "{d:?}"
        );
    }
}

/// #985: the shapes Table 5 doesn't allow that qpdf and mutool both read as no parameters are
/// read so, with `DecodeParmsIgnored`.
#[test]
fn decode_parms_shapes_the_engines_read_as_no_parameters() {
    let (two, one) = ("ASCIIHexDecode RunLengthDecode", "ASCIIHexDecode");
    let after_name = |p: Object| dict(vec![("Filter", name(one)), ("DecodeParms", p)]);
    let empty = || Object::Dict(dict(vec![]));
    let others = [
        Object::Bool(true),
        Object::Integer(5),
        Object::Real(5.0),
        Object::String(b"P".to_vec()),
        name("P"),
    ];
    let mut cases: Vec<(Dict, &str)> = vec![
        (pd(two, empty()), "- -"),
        (pd(two, arr(&[])), "- -"),
        (pd(one, arr(&[])), "-"),
        (after_name(arr(&[])), "-"),
        (after_name(arr(&[Object::Null])), "-"),
        (after_name(arr(&[empty()])), "-"),
        (after_name(arr(&[arr(&[])])), "-"),
        (pd(one, arr(&[arr(&[])])), "-"),
        (pd(two, arr(&[arr(&[]), parms("B")])), "- B"),
    ];
    for o in &others {
        cases.extend([
            (after_name(o.clone()), "-"),
            (pd(two, o.clone()), "- -"),
            (after_name(arr(std::slice::from_ref(o))), "-"),
            (pd(one, arr(std::slice::from_ref(o))), "-"),
            (pd(two, arr(&[o.clone(), parms("B")])), "- B"),
            (pd(two, arr(&[parms("A"), o.clone()])), "A -"),
        ]);
    }
    for (d, keys) in &cases {
        let want: Vec<String> = keys.split_whitespace().map(str::to_owned).collect();
        assert_eq!(parm_keys(d), Ok(want), "{d:?}");
        let kinds = chain(d).map(|c| c.tolerances().iter().collect::<Vec<_>>());
        assert_eq!(kinds, Ok(vec![Tolerance::DecodeParmsIgnored]), "{d:?}");
    }
    // A dictionary with entries is never ignored: refused for several filters or after a name.
    for (d, what) in [
        (
            pd(two, parms("A")),
            "one /DecodeParms dictionary for several filters",
        ),
        (
            after_name(arr(&[parms("A")])),
            "/DecodeParms array for a single /Filter name",
        ),
    ] {
        assert_eq!(parm_keys(&d), Err(malformed(what, 0)), "{d:?}");
    }
}

/// #985: an abbreviated name is read as its filter and reported, with the chain's other kinds,
/// in the decode's `tolerances`.
#[test]
fn an_abbreviated_name_is_reported() {
    let d = dict(vec![
        ("Filter", names("AHx ASCIIHexDecode")),
        ("DecodeParms", arr(&[])),
    ]);
    let c = chain(&d).expect("chain");
    let both = Tolerances::of(&[Tolerance::FilterAbbreviation, Tolerance::DecodeParmsIgnored]);
    assert_eq!(c.tolerances(), both);
    let l = Limits::default();
    let out = crate::decode(&c, b"34313e>", &l, &mut DecodeBudget::new(&l), &NoFlate);
    assert_eq!(out.as_ref().map(|o| o.data.as_ref()), Ok(&b"A"[..]));
    assert_eq!(out.map(|o| o.tolerances), Ok(both));
    let full = chain(&fd(names("ASCIIHexDecode"))).map(|c| c.tolerances());
    assert_eq!(full, Ok(Tolerances::NONE));
}

// ---- The decoders (item 3) ----

/// (input, expected output) pairs that decode.
fn accepts(filter: &str, cases: &[(&[u8], &[u8])]) {
    for (input, expected) in cases {
        assert_eq!(
            decode(filter, input).as_deref(),
            Ok(*expected),
            "{filter} {:?}",
            String::from_utf8_lossy(input)
        );
    }
}

/// (input, what, offset) triples that are `Malformed`.
fn refuses(filter: &str, cases: &[(&[u8], &'static str, usize)]) {
    for (input, what, offset) in cases {
        assert_eq!(
            decode(filter, input),
            Err(malformed(what, *offset)),
            "{filter} {:?}",
            String::from_utf8_lossy(input)
        );
    }
}

#[test]
fn ascii_hex() {
    accepts(
        "ASCIIHexDecode",
        &[
            (b"48656C6c6F>", b"Hello"),
            (b">", b""),
            // Every white-space byte of Table 1, between and inside pairs.
            (b"\x004\t8\n6\x0c5 \r>", b"He"),
            // An odd final digit is followed by an implied 0.
            (b"414>", b"A\x40"),
            (b"4>", b"\x40"),
            // What follows > is not read.
            (b"41>zz", b"A"),
            (b"aAfF09>", b"\xaa\xff\x09"),
        ],
    );
    let what = "ASCIIHexDecode: not a hexadecimal digit";
    refuses(
        "ASCIIHexDecode",
        &[
            (b"4g>", what, 1),
            (b"41\x0b42>", what, 2),
            (b"<41>", what, 0),
            // No `>`: refused after an odd digit, or with a NUL anywhere (#985's engine table).
            (b"414", "ASCIIHexDecode: no > at the end", 3),
            (b"4 ", "ASCIIHexDecode: no > at the end", 2),
            (b"41\x00", "ASCIIHexDecode: no > at the end", 3),
            (b"\x0041", "ASCIIHexDecode: no > at the end", 3),
        ],
    );
}

/// The tolerance kinds one filter's decode of `input` reported, or its error.
fn noted(filter: &str, input: &[u8]) -> Result<Vec<Tolerance>, FilterError> {
    let d = dict(vec![("Filter", name(filter))]);
    let l = Limits::default();
    let out = crate::decode(&chain(&d)?, input, &l, &mut DecodeBudget::new(&l), &NoFlate)?;
    Ok(out.tolerances.iter().collect())
}

/// #985: a missing end-of-data marker is read to the end where qpdf and mutool agree, and
/// reported; the strict inputs report nothing.
#[test]
fn a_missing_eod_is_read_where_the_engines_agree() {
    accepts(
        "ASCIIHexDecode",
        &[(b"", b""), (b"414243", b"ABC"), (b" 4 1\t\n\x0c\r", b"A")],
    );
    accepts(
        "RunLengthDecode",
        &[(b"", b""), (b"\x00a", b"a"), (b"\x02abc\xfex", b"abcxxx")],
    );
    let eod = Ok(vec![Tolerance::FilterEodMissing]);
    for (filter, input) in [
        ("ASCIIHexDecode", &b"41"[..]),
        ("ASCIIHexDecode", b""),
        ("RunLengthDecode", b"\x00a"),
        ("RunLengthDecode", b""),
    ] {
        assert_eq!(noted(filter, input), eod, "{filter} {input:?}");
    }
    for (filter, input) in [
        ("ASCIIHexDecode", &b"41>"[..]),
        ("ASCIIHexDecode", b"4>"),
        ("RunLengthDecode", b"\x00a\x80"),
        ("RunLengthDecode", b"\x80"),
        ("ASCII85Decode", b"5l~>"),
    ] {
        assert_eq!(noted(filter, input), Ok(vec![]), "{filter} {input:?}");
    }
}

#[test]
fn ascii85() {
    accepts(
        "ASCII85Decode",
        &[
            // Vectors from CPython's base64.a85encode.
            (b"87cURD]j7BEbo7~>", b"Hello world"),
            (b"z~>", b"\0\0\0\0"),
            (b"!!!!!~>", b"\0\0\0\0"),
            (b"s8W-!~>", b"\xff\xff\xff\xff"),
            (b"5l~>", b"A"),
            (b"5sb~>", b"AB"),
            (b"5sdp~>", b"ABC"),
            (b"5sdq,~>", b"ABCD"),
            (b"z5sdq,70~>", b"\0\0\0\0ABCDE"),
            (b"~>", b""),
            (b"\x005s\t\n\x0cd \rq,~>", b"ABCD"),
            // What follows ~> is not read.
            (b"5l~>garbage", b"A"),
        ],
    );
    refuses(
        "ASCII85Decode",
        &[
            (b"s8W-\"~>", "ASCII85Decode: group above 2^32 - 1", 4),
            (b"uu~>", "ASCII85Decode: group above 2^32 - 1", 2),
            (b"5~>", "ASCII85Decode: final group of one character", 1),
            (
                b"5sdq,5~>",
                "ASCII85Decode: final group of one character",
                6,
            ),
            (b"5z~>", "ASCII85Decode: z inside a group", 1),
            (b"5l~ >", "ASCII85Decode: ~ not followed by >", 2),
            (b"5l~", "ASCII85Decode: ~ not followed by >", 2),
            (b"<~5l~>", "ASCII85Decode: ~ not followed by >", 1),
            (b"5v~>", "ASCII85Decode: not a base-85 character", 1),
            (b"5l\x0b~>", "ASCII85Decode: not a base-85 character", 2),
            (b"", "ASCII85Decode: no ~> at the end", 0),
            (b"5sdq,", "ASCII85Decode: no ~> at the end", 5),
        ],
    );
}

#[test]
fn run_length() {
    let literal_128: Vec<u8> = [&[127u8][..], &[7u8; 128], &[128]].concat();
    accepts(
        "RunLengthDecode",
        &[
            (b"\x02abc\x80", b"abc"),
            (b"\x00a\x80", b"a"),
            (&literal_128, &[7u8; 128]),
            (b"\xffx\x80", b"xx"),
            (b"\x81x\x80", &[b'x'; 128]),
            (b"\x80", b""),
            (b"\x01ab\xfec\x80rest", b"abccc"),
        ],
    );
    refuses(
        "RunLengthDecode",
        &[
            (b"\x02ab", "RunLengthDecode: literal run cut short", 0),
            (b"\x00a\x81", "RunLengthDecode: repeat run cut short", 2),
            (b"\x00a\x01b", "RunLengthDecode: literal run cut short", 2),
        ],
    );
}

// ---- The pipeline (item 2) ----

#[test]
fn an_empty_chain_borrows_the_raw_bytes_and_charges_nothing() {
    let l = Limits::default();
    let mut budget = DecodeBudget::new(&l);
    let out = crate::decode(&Chain::empty(), b"raw", &l, &mut budget, &NoFlate);
    assert_eq!(
        out,
        Ok(Decoded {
            data: Cow::Borrowed(&b"raw"[..]),
            rest: Chain::empty(),
            tolerances: Tolerances::NONE,
        })
    );
    assert!(matches!(
        out,
        Ok(Decoded {
            data: Cow::Borrowed(_),
            ..
        })
    ));
    assert_eq!(budget.remaining(), l.max_decoded_bytes_per_job);
}

#[test]
fn stages_run_in_order_and_each_output_is_charged() -> Result<(), FilterError> {
    // RunLength data, hex-encoded: the hex stage gives 5 bytes, the run-length stage 3.
    let d = dict(vec![("Filter", names("ASCIIHexDecode RunLengthDecode"))]);
    let l = limits(100, 1000);
    let mut budget = DecodeBudget::new(&l);
    let out = crate::decode(&chain(&d)?, b"02616263 80>", &l, &mut budget, &NoFlate)?;
    assert_eq!(&*out.data, b"abc");
    assert_eq!(out.data.len(), out.data.into_owned().capacity());
    assert_eq!(out.rest, Chain::empty());
    assert_eq!(budget.remaining(), 1000 - 8);
    // The reverse order reads the hex digits as run-length data.
    let d = dict(vec![("Filter", names("RunLengthDecode ASCIIHexDecode"))]);
    let mut budget = DecodeBudget::new(&l);
    let out = crate::decode(&chain(&d)?, b"\x0261>\x80", &l, &mut budget, &NoFlate)?;
    assert_eq!(&*out.data, b"a");
    assert_eq!(budget.remaining(), 1000 - 4);
    Ok(())
}

#[test]
fn the_first_image_filter_stops_the_pipeline() -> Result<(), FilterError> {
    let l = Limits::default();
    let p = Object::Array(vec![Object::Null, parms("Q"), parms("R")]);
    let d = dict(vec![
        ("Filter", names("ASCIIHexDecode DCTDecode FlateDecode")),
        ("DecodeParms", p),
    ]);
    let c = chain(&d)?;
    let mut budget = DecodeBudget::new(&l);
    let out = crate::decode(&c, b"4142>", &l, &mut budget, &NoFlate)?;
    assert_eq!(&*out.data, b"AB");
    let rest: Vec<(Filter, Option<&Dict>)> = out
        .rest
        .stages()
        .iter()
        .map(|s| (s.filter, s.parms))
        .collect();
    let (q, r) = (
        dict(vec![("Q", Object::Integer(1))]),
        dict(vec![("R", Object::Integer(1))]),
    );
    assert_eq!(rest, [(Filter::Dct, Some(&q)), (Filter::Flate, Some(&r))]);
    for image in "CCITTFaxDecode JBIG2Decode DCTDecode JPXDecode".split_whitespace() {
        let d = dict(vec![("Filter", names(&format!("{image} LZWDecode")))]);
        let c = chain(&d)?;
        let out = crate::decode(&c, b"raw", &l, &mut budget, &NoFlate)?;
        assert!(matches!(out.data, Cow::Borrowed(_)), "{image}");
        assert_eq!(&*out.data, b"raw", "{image}");
        assert_eq!(out.rest, c, "{image}");
    }
    assert_eq!(
        budget.remaining(),
        l.max_decoded_bytes_per_job.saturating_sub(2)
    );
    Ok(())
}

#[test]
fn filters_not_decoded_yet_are_unsupported() {
    assert_eq!(
        decode("Crypt", b"x"),
        Err(FilterError::Unsupported("Crypt filter"))
    );
    // LZWDecode is decoded since #573 (tests_lzw.rs), FlateDecode since #574 (tests_flate.rs).
}

/// For each decoder, an input of `n` output bytes: at a per-stream cap of `n` it decodes, at
/// `n - 1` it fails; the same at a document budget of `n` and `n - 1`.
#[test]
fn each_decoder_at_the_output_caps_and_one_past() {
    let run_length: Vec<u8> = [&b"\x02abc"[..], &[0x81, b'x'], &[128]].concat();
    let cases: [(&str, &[u8], usize); 4] = [
        ("ASCIIHexDecode", b"41 42 43 4>", 4),
        ("ASCII85Decode", b"z5sdq,70~>", 9),
        ("RunLengthDecode", &run_length, 131),
        ("LZWDecode", crate::tests_lzw::ISO_EXAMPLE, 10),
    ];
    let stream = FilterError::LimitExceeded("decoded bytes per stream");
    let document = FilterError::LimitExceeded("decoded bytes per job");
    for (f, input, n) in cases {
        let below = n.saturating_sub(1);
        let n64 = u64::try_from(n).unwrap_or(u64::MAX);
        let at = run(f, input, &limits(n, 1 << 30)).map(|(d, _)| d.len());
        assert_eq!(at, Ok(n), "{f}");
        assert_eq!(run(f, input, &limits(below, 1 << 30)), Err(stream.clone()));
        // The document budget, with the per-stream limit above it.
        let at = run(f, input, &limits(1 << 20, n64));
        assert_eq!(at.map(|(d, left)| (d.len(), left)), Ok((n, 0)), "{f}");
        assert_eq!(
            run(f, input, &limits(1 << 20, n64.saturating_sub(1))),
            Err(document.clone())
        );
        // A tie names the per-stream limit.
        assert_eq!(
            run(f, input, &limits(below, n64.saturating_sub(1))),
            Err(stream.clone())
        );
    }
}

/// The second stage of a chain: hex gives 5 bytes of run-length data that expand to 256. At a
/// per-stream cap of 256 it decodes, at 255 the second stage fails; the document budget is far
/// above both.
#[test]
fn a_later_stage_has_the_per_stream_cap_too() {
    let d = dict(vec![("Filter", names("ASCIIHexDecode RunLengthDecode"))]);
    let input = b"81788178 80>";
    let go = |cap: usize| {
        let l = limits(cap, 1 << 30);
        let mut budget = DecodeBudget::new(&l);
        chain(&d).and_then(|c| {
            crate::decode(&c, input, &l, &mut budget, &NoFlate).map(|o| o.data.into_owned())
        })
    };
    assert_eq!(go(256), Ok(vec![b'x'; 256]));
    assert_eq!(
        go(255),
        Err(FilterError::LimitExceeded("decoded bytes per stream"))
    );
}

#[test]
fn the_count_stops_at_the_cap_before_reading_further() {
    // Over the cap after 2 runs, malformed only later: the limit is what fails, so the count
    // stopped before it read the bad bytes.
    let input: Vec<u8> = [&[0x81, b'x', 0x81, b'y'][..], &[0x05]].concat();
    assert_eq!(
        run("RunLengthDecode", &input, &limits(255, 1 << 30)),
        Err(FilterError::LimitExceeded("decoded bytes per stream"))
    );
    // The near miss: room for both runs, so the bad bytes are read.
    assert_eq!(
        run("RunLengthDecode", &input, &limits(256, 1 << 30)),
        Err(malformed("RunLengthDecode: literal run cut short", 4))
    );
}

#[test]
fn the_document_budget_spans_stages_and_calls() -> Result<(), FilterError> {
    let l = limits(100, 9);
    let mut budget = DecodeBudget::new(&l);
    // A first call takes 2 bytes.
    let h = dict(vec![("Filter", name("ASCIIHexDecode"))]);
    let out = crate::decode(&chain(&h)?, b"4142>", &l, &mut budget, &NoFlate)?;
    assert_eq!(&*out.data, b"AB");
    assert_eq!(budget.remaining(), 7);
    // A later call gets only what is left: stage 1 gives 5 bytes (2 left), stage 2 needs 3 and
    // is refused at its cap, which it is charged (#1009).
    let d = dict(vec![("Filter", names("ASCIIHexDecode RunLengthDecode"))]);
    let c = chain(&d)?;
    assert_eq!(
        crate::decode(&c, b"0261626380>", &l, &mut budget, &NoFlate),
        Err(FilterError::LimitExceeded("decoded bytes per job"))
    );
    assert_eq!(budget.remaining(), 0);
    assert_eq!(
        crate::decode(&chain(&h)?, b"41>", &l, &mut budget, &NoFlate),
        Err(FilterError::LimitExceeded("decoded bytes per job"))
    );
    // An empty output still decodes with nothing left.
    assert_eq!(
        crate::decode(&chain(&h)?, b">", &l, &mut budget, &NoFlate)?
            .data
            .len(),
        0
    );
    Ok(())
}

#[test]
fn a_malformed_stage_keeps_the_charges_before_it() -> Result<(), FilterError> {
    let l = limits(100, 100);
    let mut budget = DecodeBudget::new(&l);
    let d = dict(vec![("Filter", names("ASCIIHexDecode RunLengthDecode"))]);
    assert_eq!(
        crate::decode(&chain(&d)?, b"026162>", &l, &mut budget, &NoFlate),
        Err(malformed("RunLengthDecode: literal run cut short", 0))
    );
    assert_eq!(budget.remaining(), 97);
    Ok(())
}

/// A counting pass that fails is charged its work (#1009): at its cap, the cap, whatever count
/// it held; on any other error, the count it reached, for each decoder. The error is chosen
/// before the charge.
#[test]
fn a_failed_counting_pass_is_charged_its_work() -> Result<(), FilterError> {
    let stream = FilterError::LimitExceeded("decoded bytes per stream");
    let document = FilterError::LimitExceeded("decoded bytes per job");
    // One repeat run of 128 bytes: the count is 0 when the run passes the cap.
    let run128 = b"\x81x\x80";
    let cases = [
        // (per-stream cap, document budget, error, budget left)
        (100, 1000, &stream, 900),
        (1000, 50, &document, 0),
        // The per-stream cap sets the cap with 150 left; after the charge 50 are left, below
        // the per-stream limit, so a charge taken first would name the document.
        (100, 150, &stream, 50),
        (50, 50, &stream, 0),
    ];
    for (per_stream, per_document, want, left) in cases {
        let l = limits(per_stream, per_document);
        let mut budget = DecodeBudget::new(&l);
        let d = dict(vec![("Filter", name("RunLengthDecode"))]);
        let out = crate::decode(&chain(&d)?, run128, &l, &mut budget, &NoFlate);
        assert_eq!(out, Err(want.clone()), "{l:?}");
        assert_eq!(budget.remaining(), left, "{l:?}");
    }
    // Malformed after some output: each decoder is charged the count it reached.
    let cut_lzw = crate::tests_lzw::ISO_EXAMPLE.get(..8).unwrap_or_default();
    let rows: [(&str, &[u8], FilterError, u64); 6] = [
        (
            "ASCIIHexDecode",
            b"4142zz>",
            malformed("ASCIIHexDecode: not a hexadecimal digit", 4),
            2,
        ),
        (
            "ASCIIHexDecode",
            b"4142434",
            malformed("ASCIIHexDecode: no > at the end", 7),
            3,
        ),
        (
            "ASCII85Decode",
            b"z~x",
            malformed("ASCII85Decode: ~ not followed by >", 1),
            4,
        ),
        (
            "RunLengthDecode",
            b"\x00a\x01b",
            malformed("RunLengthDecode: literal run cut short", 2),
            1,
        ),
        (
            "RunLengthDecode",
            b"\x00a\x00b\xfe",
            malformed("RunLengthDecode: repeat run cut short", 4),
            2,
        ),
        (
            "LZWDecode",
            cut_lzw,
            malformed("LZWDecode: no EOD code (257) at the end", 8),
            10,
        ),
    ];
    for (f, input, want, charged) in rows {
        let l = limits(100, 1000);
        let mut budget = DecodeBudget::new(&l);
        let d = dict(vec![("Filter", name(f))]);
        let out = crate::decode(&chain(&d)?, input, &l, &mut budget, &NoFlate);
        assert_eq!(out, Err(want), "{f}");
        assert_eq!(budget.remaining(), 1000 - charged, "{f}");
    }
    Ok(())
}

/// A gauge whose counted bytes are always past the soft cap, so every charge is refused. It
/// counts its reads, so a test sees whether an allocation was attempted.
#[derive(Debug)]
struct Full(AtomicUsize);

impl Gauge for Full {
    fn counted(&self) -> usize {
        self.0.fetch_add(1, SeqCst);
        usize::MAX
    }

    fn hard_cap(&self) -> usize {
        1 << 30
    }
}

#[test]
fn a_refused_allocation_is_the_memory_limit_after_the_charge() {
    static FULL: Full = Full(AtomicUsize::new(0));
    assert!(crate::mem::meter().install(&FULL).is_ok());
    let d = dict(vec![("Filter", name("ASCIIHexDecode"))]);
    // Over the cap: refused before any allocation (the gauge refuses every one), charged its
    // cap of 1 (#1009).
    let tight = limits(1, 100);
    let mut budget = DecodeBudget::new(&tight);
    let out = chain(&d).and_then(|c| crate::decode(&c, b"4142>", &tight, &mut budget, &NoFlate));
    assert_eq!(
        out,
        Err(FilterError::LimitExceeded("decoded bytes per stream"))
    );
    assert_eq!(budget.remaining(), 99);
    assert_eq!(
        FULL.0.load(SeqCst),
        0,
        "no allocation attempted over the cap"
    );
    let l = limits(100, 100);
    let mut budget = DecodeBudget::new(&l);
    let out =
        chain(&d).and_then(|c| crate::decode(&c, b"4142>", &l, &mut budget, &NoFlate).map(|_| ()));
    assert_eq!(out, Err(FilterError::LimitExceeded("memory")));
    assert!(
        FULL.0.load(SeqCst) > 0,
        "the refused allocation read the gauge"
    );
    assert_eq!(budget.remaining(), 98);
    // No stage, no allocation: the raw bytes still pass.
    let empty = crate::decode(&Chain::empty(), b"x", &l, &mut budget, &NoFlate);
    assert!(matches!(
        empty,
        Ok(Decoded {
            data: Cow::Borrowed(_),
            ..
        })
    ));
    // An empty output allocates nothing either.
    let out =
        chain(&d).and_then(|c| crate::decode(&c, b">", &l, &mut budget, &NoFlate).map(|o| o.data));
    assert_eq!(out.map(|d| d.len()), Ok(0));
}

#[test]
fn errors_display() {
    assert_eq!(
        malformed("x", 3).to_string(),
        "malformed stream: x at byte 3"
    );
    assert_eq!(
        FilterError::LimitExceeded("y").to_string(),
        "limit exceeded: y"
    );
    assert_eq!(
        FilterError::Unsupported("z").to_string(),
        "not implemented: z"
    );
}
