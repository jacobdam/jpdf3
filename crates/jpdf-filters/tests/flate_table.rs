//! #1006 part 1, ADR 0025 point 4 (P14): FlateDecode's lenient readings, against the committed
//! engine table.
//!
//! `tests/engines/flate.tsv` is the output of `tests/engines/flate.py`: for every input of its
//! families (its docstring lists them), the filter entries (`form`), the payload its readings
//! refer to, the data, the strict reading of ISO 32000-2 §7.4.4 as the script computes it on its
//! own with Python's zlib (`iso`: a zlib stream through its checked Adler-32, bytes after it not
//! read), and qpdf's and mutool's decoded bytes, or `x` (`=N` stands for the payload's first N
//! bytes). This test rebuilds the payloads, takes the four base streams from the table (their
//! cells must read the whole payload), rebuilds every other input from them, the gzip members
//! and the hand-built blocks, and checks that the table holds exactly those inputs, in order.
//! Then
//! it builds each input's file and reads the stream with jpdf-syntax and jpdf-filters through
//! the miniz adapter. It checks the reader against the table:
//! - an input `iso` reads decodes to that reading and reports no kind, and both engines' readings
//!   are that reading too;
//! - the table holds no input `iso` refuses that both engines decode to the same bytes but the
//!   two `flate-window` inputs whose distance is past their header's window (`iso` is `x` there
//!   by construction, zlib doesn't check it): both engines and the reader read them alike, with
//!   no kind (#1358); the counts pin that number, 0 in every other family. A stream cut short
//!   (`flate-cut`; the form rows cut at half, with no trailer, half a trailer, or empty) qpdf
//!   decodes to the bytes before the cut,
//!   while mutool warns ("premature end of data in flate filter"), and a mutool reading with a
//!   warning is no reading (#985's rule, specs/core/filters.md); a bad header, raw deflate, gzip
//!   and invalid data both refuse. So no tolerance is added;
//! - every input `iso` refuses is `Malformed`, but for the two `flate-window` inputs past their
//!   window (above) and a wrong Adler-32 (`flate-adler`, and the form rows with one): the reader
//!   decodes the latter to the payload with no kind, as before #1006 (the miniz adapter doesn't
//!   compare the checksum). qpdf reads it so too and mutool warns ("ignoring zlib error:
//!   incorrect data check"), so it is not agreed; its refusal needs `jpdf_traits::Inflate` to
//!   report a mismatch and is #1356. The last column of `COUNTS` counts both kinds of rows (74
//!   and 2).

#![forbid(unsafe_code)]

#[cfg(test)]
mod support;

#[cfg(test)]
mod table {
    use crate::support::{self, read, unhex};
    use jpdf_filters::FilterError;
    use jpdf_syntax::Tolerances;

    const TABLE: &str = include_str!("engines/flate.tsv");

    /// The script's `FORMS`.
    const FORMS: [&str; 7] = [
        "/Filter /FlateDecode",
        "/Filter /FlateDecode /DecodeParms null",
        "/Filter /FlateDecode /DecodeParms << >>",
        "/Filter /FlateDecode /DecodeParms << /Predictor 1 >>",
        "/Filter [/FlateDecode]",
        "/Filter [/FlateDecode] /DecodeParms [null]",
        "/Filter [/ASCIIHexDecode /FlateDecode]",
    ];
    const BASES: [&str; 4] = ["text", "dyn", "stored", "multi"];
    const ALPHABET: &[u8; 18] = b"aaaaaaaabbbbccd e\n";

    /// The script's `lcg`: n values from seed 1.
    fn lcg(n: usize) -> Vec<u32> {
        let mut x: u32 = 1;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
                x >> 16
            })
            .collect()
    }

    /// The script's `PAYLOADS`.
    fn payload(name: &str) -> Vec<u8> {
        match name {
            "text" => b"The quick brown fox jumps over the lazy dog. ".repeat(8),
            "dyn" => lcg(400)
                .into_iter()
                .map(|v| ALPHABET[usize::try_from(v % 18).expect("u32")])
                .collect(),
            "stored" => lcg(300).into_iter().map(|v| v.to_le_bytes()[0]).collect(),
            _ => panic!("payload {name}"),
        }
    }

    /// RFC 1950 §8.2, written here on its own.
    fn adler(data: &[u8]) -> [u8; 4] {
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in data {
            a = a.wrapping_add(u32::from(byte)).wrapping_rem(65_521);
            b = b.wrapping_add(a).wrapping_rem(65_521);
        }
        (b << 16 | a).to_be_bytes()
    }

    /// A cell's bytes (`None` for `x`), with `=N` read as the payload's first N bytes and any
    /// other cell as hex (`support::reading` with no lead).
    fn reading(cell: &str, payload: &[u8]) -> Option<Vec<u8>> {
        match cell.strip_prefix('=') {
            Some(n) => Some(payload[..n.parse::<usize>().expect("N")].to_vec()),
            None => support::reading(cell, 0),
        }
    }

    fn flip(stream: &[u8], bit: usize) -> Vec<u8> {
        let mut out = stream.to_vec();
        let at = out.len().wrapping_sub(4).wrapping_add(bit / 8);
        out[at] ^= 0x80 >> (bit % 8);
        out
    }

    /// The lowest FLG with FDICT `fdict` that makes the check bits right for `cmf`.
    fn right_flg(cmf: u8, fdict: u8) -> u8 {
        (0..=255u8)
            .find(|&f| u16::from_be_bytes([cmf, f]).wrapping_rem(31) == 0 && f >> 5 & 1 == fdict)
            .expect("a FLG")
    }

    const INVALID: &str = "btype3 nlen code286 dist30 far clen-over clen-repeat clen-first \
                           clen-sixteen clen-nonzero near";

    /// The script's `CLEN_ORDER`, `CLEN_CODES`, `CLEN_SIXTEEN` and `CLEN_NONZERO`: (symbol,
    /// code, bits).
    const CLEN_ORDER: [u32; 18] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1];
    const CLEN_CODES: &[(u32, u32, u32)] = &[(1, 0, 1), (16, 2, 2), (18, 3, 2)];
    const CLEN_SIXTEEN: &[(u32, u32, u32)] = &[(0, 0, 2), (1, 1, 2), (16, 2, 2), (18, 3, 2)];
    const CLEN_NONZERO: &[(u32, u32, u32)] = &[(1, 0, 2), (3, 1, 2), (16, 2, 2), (18, 3, 2)];

    /// What a rebuilt row's data is beyond ISO's reading, if anything.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Fault {
        /// Nothing the test knows of: the `iso` cell decides.
        None,
        /// Its only fault is a wrong Adler-32.
        Adler,
        /// A `flate-window` row whose distance is past its header's window (`iso` is `x` by
        /// construction).
        Window,
    }

    /// The script's `Bits`: RFC 1951 §3.1.1, data elements from each byte's low-order bit,
    /// Huffman codes high-order bit first.
    #[derive(Default)]
    struct Bits(Vec<bool>);

    impl Bits {
        fn value(&mut self, v: u32, n: u32) {
            self.0.extend((0..n).map(|i| v >> i & 1 == 1));
        }
        fn code(&mut self, v: u32, n: u32) {
            self.0.extend((0..n).rev().map(|i| v >> i & 1 == 1));
        }
        fn align(&mut self) {
            let len = self.0.len().next_multiple_of(8);
            self.0.resize(len, false);
        }
        fn bytes(mut self) -> Vec<u8> {
            self.align();
            self.0
                .chunks(8)
                .map(|c| c.iter().rev().fold(0, |acc, &b| acc << 1 | u8::from(b)))
                .collect()
        }
    }

    /// §3.2.6's fixed literal/length code for `v` (only the values the script writes).
    fn fixed_lit(w: &mut Bits, v: u32) {
        match v {
            0..144 => w.code(v.wrapping_add(0x30), 8),
            256 | 257 => w.code(v.wrapping_sub(256), 7),
            286 => w.code(0xc6, 8),
            _ => panic!("literal {v}"),
        }
    }

    /// The script's `fixed_dist`, for distances 1 to 1024.
    fn fixed_dist(w: &mut Bits, d: u32) {
        let base = [
            1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769,
        ];
        let code = base.iter().rposition(|&b| b <= d).expect("a code");
        let extra = u32::try_from(code / 2).expect("small").saturating_sub(1);
        w.code(u32::try_from(code).expect("small"), 5);
        w.value(d.wrapping_sub(base[code]), extra);
    }

    /// The script's `invalid(k, kind)`.
    fn invalid(k: Option<usize>, kind: &str) -> Vec<u8> {
        let stored = payload("stored");
        let prefix = &stored[..k.unwrap_or(0)];
        let mut w = Bits::default();
        if k.is_some() {
            let len = u32::try_from(prefix.len()).expect("small");
            w.value(0, 3);
            w.align();
            w.value(len, 16);
            w.value(len ^ 0xffff, 16);
            for &b in prefix {
                w.value(u32::from(b), 8);
            }
        }
        let mut decoded = prefix.to_vec();
        w.value(1, 1);
        match kind {
            "btype3" => w.value(3, 2),
            "nlen" => {
                w.value(0, 2);
                w.align();
                w.value(5, 16);
                w.value(0, 16);
                for &b in b"abcde" {
                    w.value(u32::from(b), 8);
                }
                decoded.extend(b"abcde");
            }
            "code286" | "dist30" | "far" | "near" => {
                w.value(1, 2);
                fixed_lit(&mut w, 0x61);
                if kind == "code286" {
                    fixed_lit(&mut w, 286);
                } else {
                    fixed_lit(&mut w, 257);
                    let start = u32::try_from(prefix.len()).expect("small").wrapping_add(1);
                    match kind {
                        "dist30" => w.code(30, 5),
                        "far" => fixed_dist(&mut w, start.wrapping_add(1)),
                        _ => {
                            fixed_dist(&mut w, start);
                            decoded.push(b'a');
                            let back = usize::try_from(start).expect("small");
                            for _ in 0..3 {
                                let at = decoded.len().wrapping_sub(back);
                                decoded.push(decoded[at]);
                            }
                        }
                    }
                }
                fixed_lit(&mut w, 256);
            }
            _ => {
                w.value(2, 2);
                w.value(0, 10);
                if kind == "clen-over" {
                    w.value(0, 4);
                    for n in [1, 1, 1, 0] {
                        w.value(n, 3);
                    }
                } else {
                    let codes = match kind {
                        "clen-sixteen" => CLEN_SIXTEEN,
                        "clen-nonzero" => CLEN_NONZERO,
                        _ => CLEN_CODES,
                    };
                    w.value(14, 4);
                    for sym in CLEN_ORDER {
                        let bits = codes.iter().find(|c| c.0 == sym).map_or(0, |c| c.2);
                        w.value(bits, 3);
                    }
                    // The script's `CLEN_LEADS`: (symbol, extra value, extra bits) for the 97
                    // zeros before `a`.
                    let lead: &[(u32, u32, u32)] = match kind {
                        "clen-first" => &[(18, 86, 7)],
                        "clen-repeat" => &[(16, 0, 2), (18, 83, 7)],
                        "clen-sixteen" => &[(0, 0, 0), (16, 0, 2), (18, 82, 7)],
                        // The script's `NONZERO_LENGTHS`: a 3 for `a`, a 16 repeating it for `b`
                        // to `d`, then 155 zeros, and 1 for 256 and the distance code.
                        _ => &[(18, 86, 7), (3, 0, 0), (16, 0, 2), (18, 127, 7), (18, 6, 7)],
                    };
                    let rest: &[(u32, u32, u32)] = match kind {
                        "clen-nonzero" => &[(1, 0, 0), (1, 0, 0)],
                        _ => &[(1, 0, 0), (18, 127, 7), (18, 9, 7), (1, 0, 0), (1, 0, 0)],
                    };
                    for &(sym, extra, n) in lead.iter().chain(rest) {
                        let &(_, code, bits) = codes.iter().find(|c| c.0 == sym).expect("a symbol");
                        w.code(code, bits);
                        w.value(extra, n);
                    }
                    if kind == "clen-nonzero" {
                        // `a` to `d` are the codes 100 to 111, 256 is 0.
                        for code in 4..8 {
                            w.code(code, 3);
                        }
                        w.code(0, 1);
                        decoded.extend(b"abcd");
                    } else {
                        w.code(0, 1);
                        w.code(1, 1);
                        decoded.push(b'a');
                    }
                }
            }
        }
        [&[0x78, 0x01][..], &w.bytes(), &adler(&decoded)].concat()
    }

    /// RFC 1952 §8's CRC-32, written here on its own.
    fn crc32(data: &[u8]) -> [u8; 4] {
        let mut crc = !0u32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    crc >> 1 ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        (!crc).to_le_bytes()
    }

    /// The script's `gzip`: a gzip member around the zlib stream's deflate data.
    fn gzip(stream: &[u8], payload: &[u8]) -> Vec<u8> {
        let len = u32::try_from(payload.len()).expect("small").to_le_bytes();
        let head = [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
        let data = &stream[2..stream.len().wrapping_sub(4)];
        [&head[..], data, &crc32(payload), &len].concat()
    }

    /// One row as the test rebuilt it: (family, form, payload, data, what it holds beyond
    /// ISO's reading that the test knows of).
    type Input = (&'static str, usize, &'static str, Vec<u8>, Fault);

    fn payload_of(base: &str) -> &'static str {
        match base {
            "text" | "multi" => "text",
            "dyn" => "dyn",
            _ => "stored",
        }
    }

    /// The script's `inputs()`, from its base streams.
    fn inputs(bases: &[Vec<u8>; 4]) -> Vec<Input> {
        let mut out: Vec<Input> = Vec::new();
        for (name, b) in BASES.iter().zip(bases) {
            out.push(("flate-base", 0, payload_of(name), b.clone(), Fault::None));
        }
        for (name, b) in BASES.iter().zip(bases) {
            for n in 0..b.len() {
                out.push((
                    "flate-cut",
                    0,
                    payload_of(name),
                    b[..n].to_vec(),
                    Fault::None,
                ));
            }
        }
        let text = &bases[0];
        for flg in 0..=255u8 {
            let data = [&text[..1], &[flg], &text[2..]].concat();
            out.push(("flate-flg", 0, "text", data, Fault::None));
        }
        for cmf in 0..=255u8 {
            let data = [&[cmf, right_flg(cmf, 0)][..], &text[2..]].concat();
            out.push(("flate-cmf", 0, "text", data, Fault::None));
        }
        for dict in [&b""[..], &payload("text")] {
            let data = [&[0x78, right_flg(0x78, 1)][..], &adler(dict), &text[2..]].concat();
            out.push(("flate-dict", 0, "text", data, Fault::None));
        }
        for (name, b) in BASES.iter().zip(bases) {
            let raw = b[2..b.len().wrapping_sub(4)].to_vec();
            out.push(("flate-raw", 0, payload_of(name), raw, Fault::None));
            out.push((
                "flate-raw",
                0,
                payload_of(name),
                b[2..].to_vec(),
                Fault::None,
            ));
            let member = gzip(b, &payload(payload_of(name)));
            out.push(("flate-raw", 0, payload_of(name), member, Fault::None));
        }
        for (name, b) in [("text", &bases[0]), ("stored", &bases[2])] {
            for bit in 0..32 {
                out.push(("flate-adler", 0, name, flip(b, bit), Fault::Adler));
            }
            let body = &b[..b.len().wrapping_sub(4)];
            out.push((
                "flate-adler",
                0,
                name,
                [body, &[0; 4]].concat(),
                Fault::Adler,
            ));
            out.push((
                "flate-adler",
                0,
                name,
                [body, &adler(b"")].concat(),
                Fault::Adler,
            ));
        }
        for v in 0..=255u8 {
            let data = [&text[..], &[v]].concat();
            out.push(("flate-after", 0, "text", data, Fault::None));
        }
        for after in [&text[..], b"\r\n", &[0; 300]] {
            let data = [&text[..], after].concat();
            out.push(("flate-after", 0, "text", data, Fault::None));
        }
        // The script's `PREFIXES` × `INVALID`.
        let prefixes = [None, Some(1), Some(255), Some(256), Some(300)];
        for k in prefixes {
            for kind in INVALID.split_whitespace() {
                let data = invalid(k, kind);
                out.push(("flate-invalid", 0, "stored", data, Fault::None));
            }
        }
        // `near` with CINFO 0 (a 256-byte window) and its FLG.
        for k in prefixes {
            let near = invalid(k, "near");
            let data = [&[0x08, right_flg(0x08, 0)][..], &near[2..]].concat();
            let past = k.is_some_and(|k| k >= 256);
            let fault = if past { Fault::Window } else { Fault::None };
            out.push(("flate-window", 0, "stored", data, fault));
        }
        let len = text.len();
        let shapes = [
            (text.clone(), Fault::None),
            (text[..len / 2].to_vec(), Fault::None),
            (text[..len.wrapping_sub(4)].to_vec(), Fault::None),
            (text[..len.wrapping_sub(2)].to_vec(), Fault::None),
            (flip(text, 31), Fault::Adler),
            ([&text[..], b"x"].concat(), Fault::None),
            (text[2..len.wrapping_sub(4)].to_vec(), Fault::None),
            (Vec::new(), Fault::None),
        ];
        for form in 1..FORMS.len() {
            for (shape, fault) in &shapes {
                out.push(("flate-form", form, "text", shape.clone(), *fault));
            }
        }
        out
    }

    /// The stream's data in a form: hex then `>` before FlateDecode in form 6.
    fn body(form: usize, data: &[u8]) -> Vec<u8> {
        if form == 6 {
            let mut out: Vec<u8> = data
                .iter()
                .flat_map(|b| format!("{b:02x}").into_bytes())
                .collect();
            out.push(b'>');
            out
        } else {
            data.to_vec()
        }
    }

    /// Per family: rows, rows `iso` reads, rows `iso` refuses that both engines decode to the
    /// same bytes, rows `iso` refuses that the reader reads (a wrong Adler-32, or a distance
    /// past the window).
    const COUNTS: [(&str, usize, usize, usize, usize); 11] = [
        ("flate-base", 4, 4, 0, 0),
        ("flate-cut", 652, 0, 0, 0),
        ("flate-flg", 256, 4, 0, 0),
        ("flate-cmf", 256, 8, 0, 0),
        ("flate-dict", 2, 0, 0, 0),
        ("flate-raw", 12, 0, 0, 0),
        ("flate-adler", 68, 0, 0, 68),
        ("flate-after", 259, 259, 0, 0),
        ("flate-invalid", 55, 20, 0, 0),
        ("flate-window", 5, 3, 2, 2),
        ("flate-form", 48, 12, 0, 6),
    ];

    #[test]
    fn rows_read_as_iso_and_no_reading_past_it_is_agreed() {
        let mut lines = TABLE.lines();
        let header = lines.next().unwrap_or_default();
        assert!(
            header.starts_with(
                "# qpdf version 12.4.2; mutool version 1.28.6; zlib 1.2.12; 1617 inputs"
            ),
            "{header}"
        );
        assert_eq!(
            lines.next(),
            Some("family\tform\tpayload\tdata\tiso\tqpdf\tmutool")
        );
        let rows: Vec<Vec<&str>> = lines.map(|l| l.split('\t').collect()).collect();
        let bases: [Vec<u8>; 4] = std::array::from_fn(|i| unhex(rows[i][3]));
        let want = inputs(&bases);
        assert_eq!(rows.len(), want.len());
        let mut counts: Vec<(&str, usize, usize, usize, usize)> = Vec::new();
        for (cols, (w_family, w_form, w_payload, w_data, fault)) in rows.iter().zip(&want) {
            let line = cols.join("\t");
            let [family, form, payload_name, data, iso, qpdf, mutool] = cols[..] else {
                panic!("row: {line}");
            };
            let form: usize = form.parse().expect("form");
            let data = unhex(data);
            assert_eq!(
                (family, form, payload_name),
                (*w_family, *w_form, *w_payload),
                "{line}"
            );
            assert_eq!(&data, w_data, "{line}");
            let payload = payload(payload_name);
            if family == "flate-base" {
                let whole = format!("={}", payload.len());
                assert_eq!([iso, qpdf, mutool], [whole.as_str(); 3], "{line}");
            }
            let got = read(FORMS[form], &body(form, &data));
            let at = match counts.iter().position(|c| c.0 == family) {
                Some(at) => at,
                None => {
                    counts.push((family, 0, 0, 0, 0));
                    counts.len() - 1
                }
            };
            counts[at].1 += 1;
            let (iso, qpdf, mutool) = (
                reading(iso, &payload),
                reading(qpdf, &payload),
                reading(mutool, &payload),
            );
            if let Some(iso) = iso {
                counts[at].2 += 1;
                let engines = (qpdf.as_ref(), mutool.as_ref());
                assert_eq!(engines, (Some(&iso), Some(&iso)), "engines: {line}");
                assert_eq!(got, Ok((iso, Tolerances::NONE)), "strict: {line}");
            } else {
                if qpdf.is_some() && qpdf == mutool {
                    counts[at].3 += 1;
                }
                if *fault == Fault::Window {
                    // Both engines read it alike, as `iso`'s zlib does, and so does the reader,
                    // with no kind (#1358).
                    counts[at].4 += 1;
                    let agreed = qpdf.clone().expect("qpdf reads it");
                    assert_eq!(mutool.as_ref(), Some(&agreed), "mutool: {line}");
                    assert_eq!(got, Ok((agreed, Tolerances::NONE)), "window: {line}");
                } else if *fault == Fault::Adler {
                    counts[at].4 += 1;
                    assert_eq!(qpdf, Some(payload.clone()), "qpdf: {line}");
                    assert_eq!(mutool, None, "mutool: {line}");
                    assert_eq!(got, Ok((payload, Tolerances::NONE)), "Adler-32: {line}");
                } else {
                    assert!(
                        matches!(got, Err(FilterError::Malformed { .. })),
                        "refused, read {got:?}: {line}"
                    );
                }
            }
        }
        assert_eq!(counts, COUNTS.to_vec());
    }
}
