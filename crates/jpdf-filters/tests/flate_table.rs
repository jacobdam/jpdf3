//! #1006 part 1, ADR 0025 point 4 (P14): FlateDecode's lenient readings, against the committed
//! engine table.
//!
//! `tests/engines/flate.tsv` is the output of `tests/engines/flate.py`: for every input of its
//! families (its docstring lists them), the filter entries (`form`), the payload its readings
//! refer to, the data, the strict reading of ISO 32000-2 §7.4.4 as the script computes it on its
//! own with Python's zlib (`iso`: a zlib stream through its checked Adler-32, bytes after it not
//! read), and qpdf's and mutool's decoded bytes, or `x` (`=N` stands for the payload's first N
//! bytes). This test rebuilds the payloads, every family derived from the base streams (all but
//! `flate-raw`'s gzip rows, whose data it reads from the table) and the hand-built
//! `flate-invalid` blocks, and checks that the table holds exactly those inputs, in order. Then
//! it builds each input's file and reads the stream with jpdf-syntax and jpdf-filters through
//! the miniz adapter. It checks the reader against the table:
//! - an input `iso` reads decodes to that reading and reports no kind, and both engines' readings
//!   are that reading too;
//! - the table holds no input `iso` refuses that both engines decode to the same bytes: the counts
//!   pin that number at 0 in every family. A stream cut short (`flate-cut`; the form rows cut at
//!   half, with no trailer, half a trailer, or empty) qpdf decodes to the bytes before the cut,
//!   while mutool warns ("premature end of data in flate filter"), and a mutool reading with a
//!   warning is no reading (#985's rule, specs/core/filters.md); a bad header, raw deflate, gzip
//!   and invalid data both refuse. So no tolerance is admitted;
//! - every input `iso` refuses is `Malformed`, but for a wrong Adler-32 (`flate-adler`, and the
//!   form rows with one): the reader decodes it to the payload with no kind, as before #1006
//!   (the miniz adapter doesn't compare the checksum). qpdf reads it so too and mutool warns
//!   ("ignoring zlib error: incorrect data check"), so it is not agreed; its refusal needs
//!   `jpdf_traits::Inflate` to report a mismatch and is #1356 (the last column of `COUNTS`
//!   counts these rows).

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

    const INVALID: &str = "btype3 nlen code286 dist30 far clen-over clen-repeat near";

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
                w.value(0, 14);
                if kind == "clen-over" {
                    for n in [1, 1, 1, 0] {
                        w.value(n, 3);
                    }
                } else {
                    for _ in 0..4 {
                        w.value(2, 3);
                    }
                    w.code(1, 2);
                    w.value(0, 2);
                }
            }
        }
        [&[0x78, 0x01][..], &w.bytes(), &adler(&decoded)].concat()
    }

    /// One row as the test rebuilt it: (family, form, payload, data, whether its only fault is
    /// a wrong Adler-32), or `None` for data read from the table.
    type Input = (&'static str, usize, &'static str, Option<Vec<u8>>, bool);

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
            out.push(("flate-base", 0, payload_of(name), Some(b.clone()), false));
        }
        for (name, b) in BASES.iter().zip(bases) {
            for n in 0..b.len() {
                out.push((
                    "flate-cut",
                    0,
                    payload_of(name),
                    Some(b[..n].to_vec()),
                    false,
                ));
            }
        }
        let text = &bases[0];
        for flg in 0..=255u8 {
            let data = [&text[..1], &[flg], &text[2..]].concat();
            out.push(("flate-flg", 0, "text", Some(data), false));
        }
        for cmf in 0..=255u8 {
            let data = [&[cmf, right_flg(cmf, 0)][..], &text[2..]].concat();
            out.push(("flate-cmf", 0, "text", Some(data), false));
        }
        for dict in [&b""[..], &payload("text")] {
            let data = [&[0x78, right_flg(0x78, 1)][..], &adler(dict), &text[2..]].concat();
            out.push(("flate-dict", 0, "text", Some(data), false));
        }
        for (name, b) in BASES.iter().zip(bases) {
            let raw = b[2..b.len().wrapping_sub(4)].to_vec();
            out.push(("flate-raw", 0, payload_of(name), Some(raw), false));
            out.push((
                "flate-raw",
                0,
                payload_of(name),
                Some(b[2..].to_vec()),
                false,
            ));
            out.push(("flate-raw", 0, payload_of(name), None, false));
        }
        for (name, b) in [("text", &bases[0]), ("stored", &bases[2])] {
            for bit in 0..32 {
                out.push(("flate-adler", 0, name, Some(flip(b, bit)), true));
            }
            let body = &b[..b.len().wrapping_sub(4)];
            out.push(("flate-adler", 0, name, Some([body, &[0; 4]].concat()), true));
            out.push((
                "flate-adler",
                0,
                name,
                Some([body, &adler(b"")].concat()),
                true,
            ));
        }
        for v in 0..=255u8 {
            let data = [&text[..], &[v]].concat();
            out.push(("flate-after", 0, "text", Some(data), false));
        }
        for after in [&text[..], b"\r\n", &[0; 300]] {
            let data = [&text[..], after].concat();
            out.push(("flate-after", 0, "text", Some(data), false));
        }
        // The script's `PREFIXES` × `INVALID`, less `nlen` with no prefix.
        for k in [None, Some(1), Some(255), Some(256), Some(300)] {
            for kind in INVALID.split_whitespace() {
                if kind != "nlen" || k.is_some() {
                    let data = invalid(k, kind);
                    out.push(("flate-invalid", 0, "stored", Some(data), false));
                }
            }
        }
        let len = text.len();
        let shapes = [
            (text.clone(), false),
            (text[..len / 2].to_vec(), false),
            (text[..len.wrapping_sub(4)].to_vec(), false),
            (text[..len.wrapping_sub(2)].to_vec(), false),
            (flip(text, 31), true),
            ([&text[..], b"x"].concat(), false),
            (text[2..len.wrapping_sub(4)].to_vec(), false),
            (Vec::new(), false),
        ];
        for form in 1..FORMS.len() {
            for (shape, bad_adler) in &shapes {
                out.push(("flate-form", form, "text", Some(shape.clone()), *bad_adler));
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
    /// same bytes, rows `iso` refuses that the reader reads (a wrong Adler-32).
    const COUNTS: [(&str, usize, usize, usize, usize); 10] = [
        ("flate-base", 4, 4, 0, 0),
        ("flate-cut", 652, 0, 0, 0),
        ("flate-flg", 256, 4, 0, 0),
        ("flate-cmf", 256, 8, 0, 0),
        ("flate-dict", 2, 0, 0, 0),
        ("flate-raw", 12, 0, 0, 0),
        ("flate-adler", 68, 0, 0, 68),
        ("flate-after", 259, 259, 0, 0),
        ("flate-invalid", 39, 5, 0, 0),
        ("flate-form", 48, 12, 0, 6),
    ];

    #[test]
    fn rows_read_as_iso_and_no_reading_past_it_is_agreed() {
        let mut lines = TABLE.lines();
        let header = lines.next().unwrap_or_default();
        assert!(
            header.starts_with(
                "# qpdf version 12.4.2; mutool version 1.28.6; zlib 1.2.12; 1596 inputs"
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
        for (cols, (w_family, w_form, w_payload, w_data, bad_adler)) in rows.iter().zip(&want) {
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
            match w_data {
                Some(w) => assert_eq!(&data, w, "{line}"),
                None => assert_eq!(data[..2], [0x1f, 0x8b], "{line}"),
            }
            let payload = payload(payload_name);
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
                if *bad_adler {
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
