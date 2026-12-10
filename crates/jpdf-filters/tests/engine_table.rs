//! #985, ADR 0025 point 4 (P14): the lenient readings of ASCIIHexDecode, RunLengthDecode, the
//! abbreviated filter names and the `/DecodeParms` shapes, against the committed engine table.
//!
//! `tests/engines/filters.tsv` is the output of `tests/engines/filters.py`: for every input of
//! its families (its docstring lists them), the stream's dictionary entries and data, ISO
//! 32000-2's strict reading as the script computes it on its own (`iso`), and qpdf's and
//! mutool's decoded bytes, or `x`. This test builds the same file (a catalog, an empty page tree
//! and the stream as object 3), reads the stream with jpdf-syntax, and decodes it with
//! jpdf-filters and the miniz `Inflate`. It checks the reader against the table, not against
//! its own rules:
//! - an input ISO reads (`iso` is not `x`) decodes to that reading and reports no kind, whatever
//!   the engines do (a strict reading is not a tolerance);
//! - an input ISO refuses that both engines decode to the same bytes decodes to them and reports
//!   its family's kind, and only it;
//! - every other input is `Malformed`.
//!
//! The row counts, per family and per outcome, are pinned, so a truncated table fails.

#![forbid(unsafe_code)]

#[cfg(test)]
mod table {
    use jpdf_backends::MinizFlate;
    use jpdf_filters::{DecodeBudget, FilterError, chain, decode};
    use jpdf_syntax::{Limits, ObjRef, Object, Tolerance, Tolerances, XrefDocument};

    const TABLE: &str = include_str!("engines/filters.tsv");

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
            panic!("object 3 is not a stream: {entries}");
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

    /// The kind each family's tolerance reports.
    fn kind(family: &str) -> Tolerance {
        match family {
            "hex-sweep" | "hex-seq" | "rl" => Tolerance::FilterEodMissing,
            "name" => Tolerance::FilterAbbreviation,
            "parms" => Tolerance::DecodeParmsIgnored,
            _ => panic!("family {family}"),
        }
    }

    /// Per family: rows, rows ISO reads, rows ISO refuses that the engines agree on (the
    /// tolerance's accepted inputs).
    const COUNTS: [(&str, usize, usize, usize); 5] = [
        ("hex-sweep", 1_280, 89, 27),
        ("hex-seq", 5_602, 1_340, 32),
        ("rl", 4_156, 286, 540),
        ("name", 87, 11, 15),
        ("parms", 114, 17, 45),
    ];

    #[test]
    fn rows_read_as_iso_or_where_both_engines_agree() {
        let mut lines = TABLE.lines();
        let header = lines.next().unwrap_or_default();
        assert!(
            header.starts_with("# qpdf version 12.4.2; mutool version 1.28.6; 11239 inputs"),
            "{header}"
        );
        assert_eq!(
            lines.next(),
            Some("family\tentries\tdata\tiso\tqpdf\tmutool")
        );
        let mut counts: Vec<(&str, usize, usize, usize)> = Vec::new();
        for line in lines {
            let cols: Vec<&str> = line.split('\t').collect();
            let [family, entries, data, iso, qpdf, mutool] = cols[..] else {
                panic!("row: {line}");
            };
            let got = read(entries, &unhex(data));
            let at = match counts.iter().position(|c| c.0 == family) {
                Some(at) => at,
                None => {
                    counts.push((family, 0, 0, 0));
                    counts.len() - 1
                }
            };
            counts[at].1 += 1;
            if iso != "x" {
                counts[at].2 += 1;
                assert_eq!(got, Ok((unhex(iso), Tolerances::NONE)), "strict: {line}");
            } else if qpdf == mutool && qpdf != "x" {
                counts[at].3 += 1;
                let want = Tolerances::NONE.with(kind(family));
                assert_eq!(got, Ok((unhex(qpdf), want)), "agreed: {line}");
            } else {
                assert!(
                    matches!(got, Err(FilterError::Malformed { .. })),
                    "split or refused ({qpdf} {mutool}), read {got:?}: {line}"
                );
            }
        }
        assert_eq!(counts, COUNTS.to_vec());
    }
}
