//! #985, ADR 0025 point 4 (P14): ASCIIHexDecode with no `>`, against the committed engine table.
//!
//! `tests/engines/filters.tsv` is the output of `tests/engines/filters.py`: for every input of
//! its families (its docstring lists them), the data (after a lead of `41` pairs), ISO 32000-2's
//! strict reading as the script computes it on its own (`iso`), and qpdf's and mutool's decoded
//! bytes, or `x` (`+` stands for the lead's bytes). This test first rebuilds the script's input
//! list and checks that the table holds exactly those inputs, in order, so a missing or
//! duplicated row fails. Then it builds each input's file (a catalog, an empty page tree and the
//! stream as object 3), reads the stream with jpdf-syntax and decodes it with jpdf-filters. It
//! checks the reader against the table, not against its own rule:
//! - an input ISO reads (`iso` is not `x`) decodes to that reading and reports no kind, whatever
//!   the engines do (a strict reading is not a tolerance);
//! - an input ISO refuses that both engines decode to the same bytes decodes to them and reports
//!   `FilterEodMissing`, and only it;
//! - every other input is `Malformed`.

#![forbid(unsafe_code)]

#[cfg(test)]
mod table {
    use jpdf_backends::MinizFlate;
    use jpdf_filters::{DecodeBudget, FilterError, chain, decode};
    use jpdf_syntax::{Limits, ObjRef, Object, Tolerance, Tolerances, XrefDocument};

    const TABLE: &str = include_str!("engines/filters.tsv");

    /// The script's `LEADS`, `DIGITS`, `REPS`, `PLACES` and `PARMS`.
    const HEX: &str = "/Filter /ASCIIHexDecode";
    const LEADS: [usize; 3] = [254, 255, 256];
    const DIGITS: &[u8] = b"0123456789abcdefABCDEF";
    const REPS: [u8; 9] = [b'4', b'a', b'F', b' ', 0, 0x08, 0x0b, b'g', b'>'];
    const PLACES: [(&[u8], &[u8]); 5] = [
        (b"", b"41>"),
        (b"4", b"1>"),
        (b"41", b"42>"),
        (b"41", b""),
        (b"4", b""),
    ];
    const SPACES: &[u8] = b"        ";

    fn parms() -> Vec<(String, Vec<&'static [u8]>)> {
        let one: Vec<&[u8]> = vec![b"", b"41", b"41>", b"4", b"41 "];
        let array: Vec<&[u8]> = vec![b"", b"41", b"41>", b"4"];
        let twice: Vec<&[u8]> = vec![b"3431", b"34313e", b"3431>", b"34313e>"];
        let mut out = Vec::new();
        for v in ["null", "<< >>", "<< /Foo 1 >>", "<< /Predictor 1 >>"] {
            out.push((format!("{HEX} /DecodeParms {v}"), one.clone()));
        }
        for v in ["[null]", "[<< >>]", "<< >>"] {
            out.push((
                format!("/Filter [/ASCIIHexDecode] /DecodeParms {v}"),
                array.clone(),
            ));
        }
        for v in ["[null null]", "[<< >> null]", "[null << >>]"] {
            out.push((
                format!("/Filter [/ASCIIHexDecode /ASCIIHexDecode] /DecodeParms {v}"),
                twice.clone(),
            ));
        }
        out
    }

    type Input = (&'static str, String, usize, Vec<u8>);

    /// The script's `inputs()`: (family, dictionary entries, lead, data after the lead).
    fn inputs() -> Vec<Input> {
        let mut out: Vec<Input> = Vec::new();
        let hex = || HEX.to_owned();
        for (before, after) in &PLACES {
            for b in 0..=255u8 {
                out.push(("hex-sweep", hex(), 0, [*before, &[b], *after].concat()));
            }
        }
        for lead in LEADS {
            for (before, after) in &PLACES[3..] {
                for b in 0..=255u8 {
                    out.push(("hex-long", hex(), lead, [*before, &[b], *after].concat()));
                }
            }
        }
        for a in DIGITS {
            for b in DIGITS {
                out.push(("hex-pairs", hex(), 0, vec![*a, *b]));
            }
        }
        let mut seqs: Vec<Vec<u8>> = vec![Vec::new()];
        let mut last: Vec<Vec<u8>> = vec![Vec::new()];
        for _ in 0..4 {
            last = last
                .iter()
                .flat_map(|s| REPS.iter().map(move |r| [s.as_slice(), &[*r]].concat()))
                .collect();
            seqs.extend(last.iter().cloned());
        }
        assert_eq!(seqs.len(), 7_381);
        for s in &seqs {
            for tail in [&b""[..], SPACES] {
                out.push(("hex-seq", hex(), 0, [s.as_slice(), tail].concat()));
            }
        }
        for s in &seqs[..820] {
            for gap in 0..=s.len() {
                let (head, rest) = s.split_at(gap);
                out.push(("hex-ws", hex(), 0, [head, SPACES, rest].concat()));
            }
        }
        for (entries, datas) in parms() {
            for data in datas {
                out.push(("hex-parms", entries.clone(), 0, data.to_vec()));
            }
        }
        out
    }

    /// The file the script builds for one row (`build`, with the row as its only stream).
    fn file(entries: &str, data: &[u8]) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for obj in [
            &b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n"[..],
            b"2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n",
        ] {
            offsets.push(out.len());
            out.extend(obj);
        }
        offsets.push(out.len());
        out.extend(format!("3 0 obj\n<< /Length {} {entries} >>\nstream\n", data.len()).bytes());
        out.extend(data);
        out.extend(b"\nendstream\nendobj\n");
        let xref = out.len();
        out.extend(b"xref\n0 4\n0000000000 65535 f \n");
        for o in offsets {
            out.extend(format!("{o:010} 00000 n \n").bytes());
        }
        out.extend(
            format!("trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").bytes(),
        );
        out
    }

    /// The stream's decoded bytes and the kinds the decode reported, or the decode's error.
    fn read(entries: &str, data: &[u8]) -> Result<(Vec<u8>, Tolerances), FilterError> {
        let bytes = file(entries, data);
        let limits = Limits::default();
        let doc = XrefDocument::parse(&bytes, &limits).expect("the file parses");
        let object = doc
            .resolve(ObjRef {
                num: 3,
                generation: 0,
            })
            .expect("object 3 resolves");
        let Object::Stream(stream) = &*object else {
            panic!("object 3 is not a stream");
        };
        let raw = doc.stream_data(stream).expect("stream data");
        let mut budget = DecodeBudget::new(&limits);
        let out = decode(
            &chain(&stream.dict)?,
            &raw,
            &limits,
            &mut budget,
            &MinizFlate,
        )?;
        Ok((out.data.into_owned(), out.tolerances))
    }

    fn unhex(s: &str) -> Vec<u8> {
        s.as_bytes()
            .chunks(2)
            .map(|pair| {
                let pair = std::str::from_utf8(pair).expect("ASCII");
                u8::from_str_radix(pair, 16).expect("hex")
            })
            .collect()
    }

    /// A reading's bytes (`None` for `x`), with `+` read as the lead's bytes.
    fn reading(cell: &str, lead: usize) -> Option<Vec<u8>> {
        match cell {
            "x" => None,
            _ => Some(match cell.strip_prefix('+') {
                Some(rest) => [vec![b'A'; lead], unhex(rest)].concat(),
                None => unhex(cell),
            }),
        }
    }

    /// Per family: rows, rows ISO reads, rows ISO refuses that the engines agree on (the
    /// tolerance's accepted inputs).
    const COUNTS: [(&str, usize, usize, usize); 6] = [
        ("hex-sweep", 1_280, 89, 27),
        ("hex-long", 1_536, 6, 81),
        ("hex-pairs", 484, 0, 484),
        ("hex-seq", 14_762, 3_300, 352),
        ("hex-ws", 3_178, 648, 145),
        ("hex-parms", 44, 10, 8),
    ];

    #[test]
    fn rows_read_as_iso_or_where_both_engines_agree() {
        let mut lines = TABLE.lines();
        let header = lines.next().unwrap_or_default();
        assert!(
            header.starts_with("# qpdf version 12.4.2; mutool version 1.28.6; 21284 inputs"),
            "{header}"
        );
        assert_eq!(
            lines.next(),
            Some("family\tentries\tlead\tdata\tiso\tqpdf\tmutool")
        );
        let rows: Vec<&str> = lines.collect();
        let want = inputs();
        assert_eq!(rows.len(), want.len());
        let mut counts: Vec<(&str, usize, usize, usize)> = Vec::new();
        for (line, (w_family, w_entries, w_lead, w_data)) in rows.iter().zip(&want) {
            let cols: Vec<&str> = line.split('\t').collect();
            let [family, entries, lead, data, iso, qpdf, mutool] = cols[..] else {
                panic!("row: {line}");
            };
            let lead: usize = lead.parse().expect("lead");
            let data = unhex(data);
            let got_row = (family, entries, lead, &data);
            assert_eq!(
                got_row,
                (*w_family, w_entries.as_str(), *w_lead, w_data),
                "{line}"
            );
            let full = [b"41".repeat(lead), data].concat();
            let got = read(entries, &full);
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
                assert_eq!(got, Ok((iso, Tolerances::NONE)), "strict: {line}");
            } else if let Some(agreed) = qpdf.filter(|q| Some(q) == mutool.as_ref()) {
                counts[at].3 += 1;
                let kind = Tolerances::NONE.with(Tolerance::FilterEodMissing);
                assert_eq!(got, Ok((agreed, kind)), "agreed: {line}");
            } else {
                assert!(
                    matches!(got, Err(FilterError::Malformed { .. })),
                    "split or refused, read {got:?}: {line}"
                );
            }
        }
        assert_eq!(counts, COUNTS.to_vec());
    }
}
