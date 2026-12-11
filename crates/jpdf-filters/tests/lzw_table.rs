//! #997 part 1, ADR 0025 point 4 (P14): LZWDecode's lenient readings, against the committed
//! engine table.
//!
//! `tests/engines/lzw.tsv` is the output of `tests/engines/lzw.py`: for every input of its
//! families (its docstring lists them), the codes (after a lead of codes 65) and the tail bits,
//! whether the first code is a clear (`initial`), the strict reading of specs/core/filters.md
//! item 3 as the script computes it on its own (`iso`: ISO 32000-2 §7.4.4.2 read as a decoder,
//! which doesn't require a leading clear), and qpdf's and mutool's decoded bytes, or `x` (`+`
//! stands for the lead's bytes). This test first rebuilds
//! the script's input list, packing each input's codes on its own, and checks that the table
//! holds exactly those inputs, in order. Then it builds each input's file and reads the stream
//! with jpdf-syntax and jpdf-filters. It checks the reader against the table:
//! - an input item 3 reads decodes to that reading and reports no kind, and both engines'
//!   readings are that reading too; of these, the rows that don't begin with a clear (which
//!   §7.4.4.2's encoder begins with) are counted apart (`OMITTED`): both engines read every one
//!   alike with no warning, so if a missing leading clear is a deviation, it is one they agree
//!   on (PR #1338 S2.1; whether it needs a kind is #1339);
//! - every other input is `Malformed`, and the table holds no input item 3 refuses that both
//!   engines decode to the same bytes: the counts pin that number at 0 in every family, for the
//!   refusals measured here (a code past the table, a code into a full table, no EOD code).
//!   With valid codes (none past the table or into a full table) and no EOD code, qpdf decodes
//!   the whole codes, while mutool warns ("premature end in lzw decode"), and a mutool reading with a
//!   warning is no reading (#985's rule, specs/core/filters.md); mutool reads a code into a full
//!   table with a warning where qpdf gives no data. So no reading past item 3's is agreed;
//! - each `lzw-initial` row (`256 c 257`) has the same `iso`, `qpdf` and `mutool` cells as the
//!   `lzw-first` row `c 257`.

#![forbid(unsafe_code)]

#[cfg(test)]
mod support;

#[cfg(test)]
mod table {
    use crate::support::{read, reading};
    use jpdf_filters::FilterError;
    use jpdf_syntax::Tolerances;

    const TABLE: &str = include_str!("engines/lzw.tsv");

    /// The script's constants (§7.4.4.2).
    const CLEAR: u16 = 256;
    const EOD: u16 = 257;
    const FIRST: u16 = 258;
    const TABLE_SIZE: u16 = 4096;
    const EDGES: [u16; 11] = [
        510, 511, 512, 1022, 1023, 1024, 2046, 2047, 2048, 4094, 4095,
    ];
    /// The lead that fills the table.
    const FULL: usize = 3_839;
    const EOD_CODES: [u16; 8] = [65, 66, 258, 67, 260, 68, 69, 70];
    const CUT_FROM: [usize; 3] = [600, 1_200, 2_400];

    /// The script's `FULL_TAILS`, one list per `|`.
    fn full_tails() -> Vec<Vec<u16>> {
        "257 | 65 257 | 4095 257 | 65 | 4095 | | 256 65 257 | 65 256 66 257 | 65 65 257 \
         | 4095 256 65 257 | 256 | 256 258 257 | 258 257"
            .split('|')
            .map(|t| {
                t.split_whitespace()
                    .map(|c| c.parse().expect("code"))
                    .collect()
            })
            .collect()
    }

    /// Table 8: the width of the next code with `n` entries defined.
    fn width(n: u16, early: u16) -> u32 {
        match n.wrapping_add(early) {
            0..512 => 9,
            512..1024 => 10,
            1024..2048 => 11,
            _ => 12,
        }
    }

    /// The script's `code_bits`: each code high-order bit first at the width a decoder reads
    /// it, as a list of bits.
    fn code_bits(codes: &[u16], early: u16) -> Vec<bool> {
        let (mut bits, mut n, mut prev) = (Vec::new(), FIRST, None);
        for &c in codes {
            let w = width(n, early);
            assert!(u32::from(c) < 1 << w, "{c} in {w} bits");
            bits.extend((0..w).rev().map(|i| c >> i & 1 == 1));
            if c == CLEAR {
                (n, prev) = (FIRST, None);
            } else if c != EOD {
                if prev.is_some() && n < TABLE_SIZE {
                    n = n.wrapping_add(1);
                }
                prev = Some(c);
            }
        }
        bits
    }

    /// The script's `pack`: the codes, then the tail bits (`0`/`1` characters), then zero
    /// bits up to a whole byte.
    fn pack(codes: &[u16], early: u16, tail: &str) -> Vec<u8> {
        let mut bits = code_bits(codes, early);
        bits.extend(tail.bytes().map(|b| b == b'1'));
        bits.resize(bits.len().next_multiple_of(8), false);
        bits.chunks(8)
            .map(|byte| byte.iter().fold(0, |acc, &b| acc << 1 | u8::from(b)))
            .collect()
    }

    /// The script's `cut_lead`.
    fn cut_lead(start: usize, early: u16) -> usize {
        let mut lead = start;
        // The next free entry after the lead, and the zero bits after it up to a byte boundary.
        let end = |lead: usize| u16::try_from(lead).expect("lead").wrapping_add(EOD);
        let pad = |lead: usize| {
            let len = code_bits(&vec![65; lead], early).len();
            len.next_multiple_of(8).wrapping_sub(len)
        };
        while pad(lead).wrapping_add(8) >= width(end(lead), early) as usize {
            lead = lead.wrapping_add(1);
        }
        lead
    }

    type Input = (&'static str, u16, usize, Vec<u16>, String);

    fn bits(v: usize, n: usize) -> String {
        if n == 0 {
            String::new()
        } else {
            format!("{v:0n$b}")
        }
    }

    /// The script's `inputs()`: (family, early, lead, codes after the lead, tail bits).
    fn inputs() -> Vec<Input> {
        let mut out: Vec<Input> = Vec::new();
        let befores: [(&str, &[u16]); 5] = [
            ("lzw-first", &[]),
            ("lzw-second", &[65]),
            ("lzw-third", &[65, 66]),
            ("lzw-clear", &[65, 66, CLEAR]),
            ("lzw-initial", &[CLEAR]),
        ];
        for (family, before) in befores {
            for c in 0..512 {
                let codes = [before, &[c, EOD]].concat();
                out.push((family, 1, 0, codes, String::new()));
            }
        }
        for early in [0, 1] {
            for n in EDGES {
                // A lead of `n - 257` codes leaves `n` entries defined.
                let lead = usize::from(n.wrapping_sub(EOD));
                let top = (1u16 << width(n, early)).wrapping_sub(1);
                let mut cs = vec![n.wrapping_sub(1), n, n.wrapping_add(1), top];
                cs.sort_unstable();
                cs.dedup();
                for c in cs.into_iter().filter(|&c| c <= top) {
                    out.push(("lzw-edge", early, lead, vec![c, EOD], String::new()));
                }
            }
        }
        for early in [0, 1] {
            for n in EDGES {
                // One code shorter, then a 66: entry `n - 1` is `AB`, `n` would be `BB`.
                let lead = usize::from(n.wrapping_sub(FIRST));
                let top = (1u16 << width(n, early)).wrapping_sub(1);
                let mut cs = vec![n.wrapping_sub(1), n, n.wrapping_add(1), top];
                cs.sort_unstable();
                cs.dedup();
                for c in cs.into_iter().filter(|&c| c <= top) {
                    let codes = vec![66, c, EOD];
                    out.push(("lzw-edge-b", early, lead, codes, String::new()));
                }
            }
        }
        for early in [0, 1] {
            for codes in full_tails() {
                out.push(("lzw-full", early, FULL, codes, String::new()));
            }
        }
        for k in 0..=8usize {
            let used = k.wrapping_mul(9);
            let free = used.next_multiple_of(8).wrapping_sub(used);
            for v in 0..1 << free {
                let codes = EOD_CODES[..k].to_vec();
                out.push(("lzw-eod", 1, 0, codes, bits(v, free)));
            }
        }
        for k in [0, 8] {
            for b in 0..256 {
                out.push(("lzw-cut", 1, 0, EOD_CODES[..k].to_vec(), bits(b, 8)));
            }
        }
        for early in [0, 1] {
            for start in CUT_FROM {
                let lead = cut_lead(start, early);
                for b in 0..256 {
                    out.push(("lzw-cut", early, lead, Vec::new(), bits(b, 8)));
                }
            }
        }
        out
    }

    fn entries(early: u16) -> &'static str {
        match early {
            0 => "/Filter /LZWDecode /DecodeParms << /EarlyChange 0 >>",
            _ => "/Filter /LZWDecode",
        }
    }

    /// Per family: rows, rows ISO reads, rows ISO refuses that both engines decode to the same
    /// bytes.
    const COUNTS: [(&str, usize, usize, usize); 10] = [
        ("lzw-first", 512, 258, 0),
        ("lzw-second", 512, 259, 0),
        ("lzw-third", 512, 260, 0),
        ("lzw-clear", 512, 258, 0),
        ("lzw-initial", 512, 258, 0),
        ("lzw-edge", 70, 44, 0),
        ("lzw-edge-b", 70, 44, 0),
        ("lzw-full", 26, 4, 0),
        ("lzw-eod", 256, 0, 0),
        ("lzw-cut", 2_048, 0, 0),
    ];

    /// Rows item 3 reads whose first code is not a clear.
    const OMITTED: usize = 1_126;

    #[test]
    fn rows_read_as_iso_and_no_reading_past_it_is_agreed() {
        let mut lines = TABLE.lines();
        let header = lines.next().unwrap_or_default();
        assert!(
            header.starts_with("# qpdf version 12.4.2; mutool version 1.28.6; 5030 inputs"),
            "{header}"
        );
        assert_eq!(
            lines.next(),
            Some("family\tearly\tlead\tcodes\ttail\tinitial\tiso\tqpdf\tmutool")
        );
        let rows: Vec<&str> = lines.collect();
        let want = inputs();
        assert_eq!(rows.len(), want.len());
        let mut counts: Vec<(&str, usize, usize, usize)> = Vec::new();
        let mut omitted = 0usize;
        // `lzw-first` cells by their codes, for the `lzw-initial` rows (`256` and the same codes).
        let mut first: std::collections::HashMap<String, [&str; 3]> = Default::default();
        for (line, (w_family, w_early, w_lead, w_codes, w_tail)) in rows.iter().zip(&want) {
            let cols: Vec<&str> = line.split('\t').collect();
            let [family, early, lead, codes, tail, initial, iso, qpdf, mutool] = cols[..] else {
                panic!("row: {line}");
            };
            match family {
                "lzw-first" => {
                    first.insert(codes.to_owned(), [iso, qpdf, mutool]);
                }
                "lzw-initial" => {
                    let c = codes.strip_prefix("256 ").expect("an initial clear");
                    let cells = first.get(c).expect("its lzw-first row");
                    assert_eq!(*cells, [iso, qpdf, mutool], "{line}");
                }
                _ => {}
            }
            let early: u16 = early.parse().expect("early");
            let lead: usize = lead.parse().expect("lead");
            let codes: Vec<u16> = codes
                .split_whitespace()
                .map(|c| c.parse().expect("code"))
                .collect();
            let got_row = (family, early, lead, &codes, tail);
            let want_row = (*w_family, *w_early, *w_lead, w_codes, w_tail.as_str());
            assert_eq!(got_row, want_row, "{line}");
            let all = [vec![65; lead], codes].concat();
            let begins_clear = all.first() == Some(&CLEAR);
            assert_eq!(initial, if begins_clear { "1" } else { "0" }, "{line}");
            let data = pack(&all, early, tail);
            let got = read(entries(early), &data);
            let at = match counts.iter().position(|c| c.0 == family) {
                Some(at) => at,
                None => {
                    counts.push((family, 0, 0, 0));
                    counts.len() - 1
                }
            };
            counts[at].1 += 1;
            let (iso, qpdf, mutool) = (
                reading(iso, lead),
                reading(qpdf, lead),
                reading(mutool, lead),
            );
            if let Some(iso) = iso {
                counts[at].2 += 1;
                if !begins_clear {
                    omitted = omitted.wrapping_add(1);
                }
                let engines = (qpdf.as_ref(), mutool.as_ref());
                assert_eq!(engines, (Some(&iso), Some(&iso)), "engines: {line}");
                assert_eq!(got, Ok((iso, Tolerances::NONE)), "strict: {line}");
            } else {
                if qpdf.is_some() && qpdf == mutool {
                    counts[at].3 += 1;
                }
                assert!(
                    matches!(got, Err(FilterError::Malformed { .. })),
                    "refused, read {got:?}: {line}"
                );
            }
        }
        assert_eq!(counts, COUNTS.to_vec());
        assert_eq!(omitted, OMITTED);
    }
}
