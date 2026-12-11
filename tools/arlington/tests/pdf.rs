//! specs/tooling/arlington.md item 13: every vendored sample written as a PDF file has a correct
//! xref table (offsets checked by hand) and reads back through jpdf-syntax as the same objects.

use std::path::Path;

use jpdf_arlington::model::Version;
use jpdf_arlington::pdf::{self, Layout, MAX_SEED_BYTES, ROOT_OBJECT};
use jpdf_arlington::samples::{Cos, Label, Options};
use jpdf_arlington::{Model, Source, load};
use jpdf_syntax::{Limits, ObjRef, Object, XrefDocument};

const V2: Version = Version { major: 2, minor: 0 };

#[cfg(test)]
fn model() -> Model {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    load(&Source::Vendored(root.join("data"))).expect("vendored model loads")
}

#[cfg(test)]
/// The decimal number after `prefix` at the start of `bytes`, and the rest.
fn number_after<'a>(bytes: &'a [u8], prefix: &[u8]) -> Result<(usize, &'a [u8]), String> {
    let rest = bytes
        .strip_prefix(prefix)
        .ok_or_else(|| format!("expected {:?}", String::from_utf8_lossy(prefix)))?;
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    let text = std::str::from_utf8(rest.get(..digits).unwrap_or_default()).unwrap_or_default();
    let n = text.parse().map_err(|e| format!("{text:?}: {e}"))?;
    Ok((n, rest.get(digits..).unwrap_or_default()))
}

#[cfg(test)]
/// Reads the xref table the way jpdf-testgen lays it out (§7.5.4) and checks that `startxref`
/// points at it, that it has one in-use entry per object plus the free head, that each offset
/// is where `N 0 obj` starts, and that the trailer's `/Size` and `/Root` are right.
fn check_xref(file: &[u8], objects: usize) -> Result<(), String> {
    let tail = file
        .rsplitn(2, |&b| b == b's')
        .next()
        .ok_or("no startxref")?;
    let (xref_at, rest) = number_after(tail, b"tartxref\n")?;
    if rest != b"\n%%EOF\n" {
        return Err("bad file end".into());
    }
    let section = file.get(xref_at..).ok_or("startxref past the end")?;
    let size = objects.checked_add(1).ok_or("too many objects")?;
    let (first, rest) = number_after(section, b"xref\n")?;
    let (count, rest) = number_after(rest, b" ")?;
    if (first, count) != (0, size) {
        return Err(format!("subsection {first} {count}, want 0 {size}"));
    }
    let entries = rest
        .strip_prefix(b"\n")
        .ok_or("no EOL after the subsection")?;
    let (table, trailer) = entries
        .split_at_checked(size.checked_mul(20).ok_or("too many objects")?)
        .ok_or("short table")?;
    let mut rows = table.chunks(20).enumerate();
    if rows.next().map(|(_, head)| head) != Some(&b"0000000000 65535 f\r\n"[..]) {
        return Err("bad free entry".into());
    }
    for (num, entry) in rows {
        let text = std::str::from_utf8(entry).map_err(|e| e.to_string())?;
        let offset: usize = text
            .get(..10)
            .unwrap_or_default()
            .parse()
            .map_err(|_| text)?;
        if text.get(10..) != Some(" 00000 n\r\n") {
            return Err(format!("entry {num}: {text:?}"));
        }
        let at = file.get(offset..).ok_or("offset past the end")?;
        if !at.starts_with(format!("{num} 0 obj\n").as_bytes()) {
            return Err(format!("entry {num}: offset {offset} is not its object"));
        }
        if offset >= xref_at {
            return Err(format!("entry {num}: offset {offset} after the table"));
        }
    }
    let want = format!("trailer\n<< /Size {size} /Root 1 0 R  >>\nstartxref\n");
    if !trailer.starts_with(want.as_bytes()) {
        return Err(format!("trailer {:?}", String::from_utf8_lossy(trailer)));
    }
    Ok(())
}

#[cfg(test)]
/// Whether `obj`, read back, is `cos`; references are followed through `doc`.
fn same(doc: &XrefDocument, cos: &Cos, obj: &Object, at: &str) -> Result<(), String> {
    let resolve = |obj: &Object| match obj {
        Object::Ref(r) => doc.resolve(*r).map_err(|e| format!("{at}: {e}")),
        other => Err(format!("{at}: {other:?} where a reference belongs")),
    };
    let dict = |want: &[(String, Cos)], got: &jpdf_syntax::Dict| {
        if want.len() != got.0.len() {
            return Err(format!("{at}: {} keys, read {}", want.len(), got.0.len()));
        }
        for ((k, v), (gk, gv)) in want.iter().zip(&got.0) {
            if k.as_bytes() != gk.as_slice() {
                return Err(format!(
                    "{at}: key {k}, read {}",
                    String::from_utf8_lossy(gk)
                ));
            }
            same(doc, v, gv, &format!("{at}/{k}"))?;
        }
        Ok(())
    };
    match (cos, obj) {
        (Cos::Indirect(inner), _) => same(doc, inner, &*resolve(obj)?, at),
        (Cos::Stream(want), Object::Stream(s)) => {
            if want
                .iter()
                .any(|(k, v)| k == "Length" && *v == Cos::Number(dec(0, 0)))
                && !doc
                    .stream_data(s)
                    .map_err(|e| format!("{at}: {e}"))?
                    .is_empty()
            {
                return Err(format!("{at}: stream data is not empty"));
            }
            dict(want, &s.dict)
        }
        (Cos::Stream(_), Object::Ref(_)) => same(doc, cos, &*resolve(obj)?, at),
        (Cos::Dict(want), Object::Dict(got)) => dict(want, got),
        (Cos::Array(want), Object::Array(got)) if want.len() == got.len() => want
            .iter()
            .zip(got)
            .enumerate()
            .try_for_each(|(i, (w, g))| same(doc, w, g, &format!("{at}[{i}]"))),
        (Cos::Null, Object::Null) => Ok(()),
        (Cos::Bool(a), Object::Bool(b)) if a == b => Ok(()),
        (Cos::Name(a), Object::Name(b)) if a.as_bytes() == b.as_slice() => Ok(()),
        (Cos::String(a), Object::String(b)) if a == b => Ok(()),
        (Cos::Number(d), Object::Integer(i)) if d.scale == 0 && d.mantissa == *i => Ok(()),
        (Cos::Number(d), Object::Real(r)) if d.scale > 0 => {
            let want = d.mantissa as f64 / 10f64.powi(i32::from(d.scale));
            if (want - r).abs() <= 1e-9 * want.abs().max(1.0) {
                Ok(())
            } else {
                Err(format!("{at}: {want}, read {r}"))
            }
        }
        _ => Err(format!("{at}: wrote {cos:?}, read {obj:?}")),
    }
}

#[cfg(test)]
fn dec(mantissa: i64, scale: u8) -> jpdf_arlington::values::Decimal {
    jpdf_arlington::values::Decimal { mantissa, scale }
}

#[cfg(test)]
fn check_file(object: &str, value: &Cos, layout: &Layout) -> Result<(), String> {
    let file = pdf::file(layout, V2);
    if !file.starts_with(b"%PDF-2.0\n") {
        return Err("header".into());
    }
    check_xref(&file, layout.objects.len())?;
    let doc = XrefDocument::parse(&file, &Limits::default(), Box::new(jpdf_syntax::NoDecoder))
        .map_err(|e| e.to_string())?;
    let num = u32::try_from(layout.sample).map_err(|e| e.to_string())?;
    let read = doc
        .resolve(ObjRef { num, generation: 0 })
        .map_err(|e| e.to_string())?;
    let top = match value {
        Cos::Indirect(inner) => inner,
        other => other,
    };
    same(&doc, top, &read, object)?;
    // Every object resolves, the fixed catalog and page tree included.
    for num in 1..=layout.objects.len() {
        let num = u32::try_from(num).map_err(|e| e.to_string())?;
        doc.resolve(ObjRef { num, generation: 0 })
            .map_err(|e| format!("object {num}: {e}"))?;
    }
    Ok(())
}

#[test]
fn every_vendored_sample_reads_back() {
    let model = model();
    let opts = OPTS;
    let (written, failed) = pdf::write_all(&model, &opts);
    assert_eq!(failed, [], "every generated sample is written");
    let mut problems = Vec::new();
    let mut objects = std::collections::BTreeSet::new();
    let (mut minimal, mut full, mut most) = (0, 0, 0);
    for w in &written {
        objects.insert(w.object.as_str());
        minimal += usize::from(w.label == Label::Minimal);
        full += usize::from(w.label == Label::Full);
        most = most.max(w.layout.objects.len());
        let generated =
            jpdf_arlington::samples::generate(&model, &w.object, &opts).expect("generated before");
        let sample = generated.samples.get(w.index).expect("its index");
        assert_eq!(sample.label, w.label);
        if let Err(e) = check_file(&w.object, &sample.value, &w.layout) {
            problems.push(format!("{} ({}): {e}", w.object, w.label));
        }
    }
    eprintln!(
        "{} files of {} objects, most objects in one file {most}",
        written.len(),
        objects.len()
    );
    assert!(
        problems.is_empty(),
        "{} file(s) wrong, the first: {:?}",
        problems.len(),
        problems.iter().take(3).collect::<Vec<_>>()
    );
    // Item 12's counts: every generated sample has a file.
    assert_eq!((minimal, full, objects.len()), (568, 568, 568));
    // Item 13's counts.
    assert_eq!((written.len(), most), (6811, 21));
    let catalog = written
        .iter()
        .find(|w| w.object == ROOT_OBJECT)
        .expect("a catalog sample");
    assert_eq!(catalog.layout.sample, 1);
    assert!(
        catalog
            .layout
            .objects
            .first()
            .is_some_and(|b| b.starts_with(b"<< /Type /Catalog")),
        "the catalog sample is the root"
    );
}

#[test]
fn seeds_are_chunk_inputs_of_minimal_and_full_samples() {
    let model = model();
    let opts = OPTS;
    let seeds = pdf::seeds(&model, &opts);
    eprintln!("{} seeds", seeds.len());
    assert_eq!(seeds.len(), 670, "item 13's count");
    let (written, _) = pdf::write_all(&model, &opts);
    let layouts: std::collections::BTreeMap<String, &Layout> = written
        .iter()
        .filter_map(|w| {
            let label = match w.label {
                Label::Minimal => "minimal",
                Label::Full => "full",
                _ => return None,
            };
            Some((format!("arlington-{}-{label}.bin", w.object), &w.layout))
        })
        .collect();
    let mut names = std::collections::BTreeSet::new();
    for (name, bytes) in &seeds {
        // Exactly its sample's objects, in order, with no trailer extras.
        let layout = layouts
            .get(name)
            .unwrap_or_else(|| panic!("{name}: no sample"));
        let bodies: Vec<&[u8]> = layout.objects.iter().map(Vec::as_slice).collect();
        assert_eq!(
            jpdf_testgen::from_fuzz_chunks(bytes),
            jpdf_testgen::classic_pdf(&bodies, b""),
            "{name}"
        );
        assert!(names.insert(name.clone()), "{name} twice");
        assert!(
            name.starts_with("arlington-")
                && (name.ends_with("-minimal.bin") || name.ends_with("-full.bin")),
            "{name}"
        );
        assert!(bytes.len() <= MAX_SEED_BYTES, "{name}");
        // The template wraps it in a file whose xref table is right and whose root resolves.
        let file = jpdf_testgen::from_fuzz_chunks(bytes);
        let doc = XrefDocument::parse(&file, &Limits::default(), Box::new(jpdf_syntax::NoDecoder))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let root = doc.trailer().get(b"Root").and_then(Object::as_ref);
        assert!(root.is_some_and(|r| doc.resolve(r).is_ok()), "{name}");
    }
    assert!(names.contains("arlington-Catalog-minimal.bin"));
    assert!(names.contains("arlington-Catalog-full.bin"));
    // Deterministic.
    assert_eq!(pdf::seeds(&model, &opts), seeds);
}

const HEADER: &str = "Key\tType\tSinceVersion\tDeprecatedIn\tRequired\tIndirectReference\t\
                      Inheritable\tDefaultValue\tPossibleValues\tSpecialCase\tLink\tNote\n";

#[cfg(test)]
/// A small invented model (no Arlington text) in a scratch directory: `Doc` with a required
/// name, an optional integer in 0–9 and a required indirect `Kid`, whose one key is a string.
fn tiny_dir(name: &str) -> std::path::PathBuf {
    let dir = scratch(name).join("tsv");
    std::fs::create_dir_all(&dir).expect("scratch");
    let doc = "Type\tname\t1.0\t\tTRUE\tFALSE\tFALSE\t\t[Doc]\t\t\t\n\
               Count\tinteger\t1.0\t\tFALSE\tFALSE\tFALSE\t\t\tfn:Eval((@Count>=0) && (@Count<=9))\t\t\n\
               Kid\tdictionary\t1.0\t\tTRUE\tTRUE\tFALSE\t\t\t\t[Kid]\t\n";
    let kid = "V\tstring\t1.0\t\tTRUE\tFALSE\tFALSE\t\t\t\t\t\n";
    for (file, rows) in [("Doc.tsv", doc), ("Kid.tsv", kid)] {
        std::fs::write(dir.join(file), format!("{HEADER}{rows}")).expect("fixture");
    }
    dir
}

#[cfg(test)]
fn fixtures(tag: &str) -> Model {
    load(&Source::Dir(tiny_dir(tag))).expect("fixtures load")
}

#[cfg(test)]
fn scratch(name: &str) -> std::path::PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("pdf")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    d
}

const OPTS: Options = Options {
    version: V2,
    max_depth: 3,
};

#[test]
fn write_dir_writes_every_file_and_the_index() {
    let model = fixtures("write-model");
    let out = scratch("write").join("sub/pdfs");
    let n = pdf::write_dir(&model, &OPTS, &out).expect("writes");
    let (written, _) = pdf::write_all(&model, &OPTS);
    assert_eq!(n, written.len());
    assert!(n >= 4, "{n}");
    let index = std::fs::read_to_string(out.join("index.tsv")).expect("index");
    let mut rows = index.lines();
    assert_eq!(rows.next(), Some("file\tobject\tlabel"));
    for w in &written {
        let name = format!("{}-{}.pdf", w.object, w.index);
        assert_eq!(
            rows.next(),
            Some(format!("{name}\t{}\t{}", w.object, w.label).as_str())
        );
        let bytes = std::fs::read(out.join(&name)).expect("file");
        assert_eq!(bytes, pdf::file(&w.layout, V2), "{name}");
    }
    assert_eq!(rows.next(), None);
    let mut names: Vec<String> = std::fs::read_dir(&out)
        .expect("dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names.len(), n + 1, "{names:?}");
    // An existing directory is refused and left as it is.
    let again = pdf::write_dir(&model, &OPTS, &out)
        .map(|_| ())
        .map_err(|e| e.to_string());
    assert_eq!(
        again,
        Err(format!("pdfs: {} exists; delete it first", out.display()))
    );
    assert_eq!(std::fs::read_dir(&out).expect("dir").count(), n + 1);
}

#[test]
fn write_dir_writes_nothing_for_a_sample_it_cannot_write() {
    let mut model = fixtures("nul-model");
    let root = model.objects.get_mut("Doc").expect("Doc");
    let key = root.keys.first_mut().expect("a key");
    key.key = jpdf_arlington::model::KeyName::Name("Ty\0pe".into());
    let out = scratch("nul");
    let e = pdf::write_dir(&model, &OPTS, &out)
        .map(|_| ())
        .map_err(|e| e.to_string());
    let e = e.expect_err("refused");
    assert!(e.starts_with("pdfs: Doc ("), "{e}");
    assert!(e.contains("holds a NUL byte"), "{e}");
    assert!(!out.exists());

    let mut model = fixtures("name-model");
    let mut leaf = model.objects.remove("Doc").expect("Doc");
    leaf.name = "../Doc".into();
    model.objects.insert(leaf.name.clone(), leaf);
    let e = pdf::write_dir(&model, &OPTS, &out)
        .map(|_| ())
        .map_err(|e| e.to_string());
    assert_eq!(e, Err("pdfs: \"../Doc\" is not a file name".into()));
    assert!(!out.exists());
}

#[test]
fn cli_pdfs() {
    let exe = env!("CARGO_BIN_EXE_jpdf-arlington");
    let run = |args: &[&str]| {
        std::process::Command::new(exe)
            .args(args)
            .output()
            .expect("runs")
    };
    let f = tiny_dir("cli-model");
    let f = f.to_str().expect("UTF-8 path");
    let out = scratch("cli");
    let o = out.to_str().expect("UTF-8 path");
    let ok = run(&[
        "pdfs",
        "--tsv",
        f,
        "--out",
        o,
        "--version",
        "1.7",
        "--depth",
        "1",
    ]);
    assert_eq!(ok.status.code(), Some(0), "{ok:?}");
    let opts = Options {
        version: Version { major: 1, minor: 7 },
        max_depth: 1,
    };
    let (written, _) = pdf::write_all(&fixtures("cli-check-model"), &opts);
    let msg = String::from_utf8_lossy(&ok.stderr);
    assert!(
        msg.contains(&format!(
            "wrote {o} ({} files at 1.7, depth 1)",
            written.len()
        )),
        "{msg}"
    );
    let first = written.first().expect("a sample");
    let bytes = std::fs::read(out.join(format!("{}-{}.pdf", first.object, first.index)));
    assert_eq!(bytes.ok(), Some(pdf::file(&first.layout, opts.version)));
    // An existing directory: exit 1; usage errors: exit 2.
    assert_eq!(
        run(&["pdfs", "--tsv", f, "--out", o]).status.code(),
        Some(1)
    );
    assert_eq!(run(&["pdfs", "--tsv", f]).status.code(), Some(2));
    assert_eq!(
        run(&["pdfs", "--tsv", f, "--out", o, "--depth", "9"])
            .status
            .code(),
        Some(2)
    );
}
