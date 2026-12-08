//! PDF bytes from the generated objects (specs/tooling/arlington.md item 13, issue #592).
//!
//! [`objects`] writes one [`Cos`] sample as numbered object bodies (ISO 32000-2 §7.3, written
//! strictly), [`file`] puts them into a one-revision file through jpdf-testgen's xref writer, and
//! [`seeds`] writes the minimal and full samples of every object in jpdf-testgen's
//! `engine_objects` chunk format for the fuzz seeds (specs/tooling/fuzz.md item 3).

use std::collections::BTreeSet;
use std::fmt;
use std::io::Write as _;
use std::path::Path;

use crate::model::Version;
use crate::samples::{self, Cos, Label, Options};
use crate::values::Decimal;
use crate::{Error, Model};

/// The object a file's `/Root` names (ISO 32000-2 §7.7.2): its samples are object 1 of their
/// file; any other object's sample follows a fixed catalog and empty page tree.
pub const ROOT_OBJECT: &str = "Catalog";
/// Deepest array, dictionary or indirect nesting [`objects`] writes.
pub const MAX_NESTING: usize = 64;
/// Largest seed [`seeds`] keeps: libFuzzer's default input length (specs/tooling/fuzz.md Limits).
pub const MAX_SEED_BYTES: usize = 4096;

/// Body of object 1 when the sample is not the catalog.
const CATALOG: &[u8] = b"<< /Type /Catalog /Pages 2 0 R >>";
/// Body of object 2 when the sample is not the catalog.
const PAGES: &[u8] = b"<< /Type /Pages /Kids [] /Count 0 >>";

/// Why a sample can't be written strictly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    /// A name holding the byte 0, which no name may hold (§7.3.5).
    NulInName(String),
    /// A dictionary naming this key twice (§7.3.7).
    DuplicateKey(String),
    /// Nesting past [`MAX_NESTING`].
    TooDeep,
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NulInName(n) => write!(f, "name {n:?} holds a NUL byte"),
            Self::DuplicateKey(k) => write!(f, "key /{k} given twice"),
            Self::TooDeep => write!(f, "nested deeper than {MAX_NESTING}"),
        }
    }
}

impl std::error::Error for WriteError {}

/// The bodies of the objects numbered from `first`: `value` itself is object `first` (an
/// [`Cos::Indirect`] at the top is unwrapped), and each indirect value and each stream inside
/// it gets the next number, depth first, in the order written. A stream is always written as
/// an indirect object, wherever it stands (§7.3.8.1).
pub fn objects(value: &Cos, first: usize) -> Result<Vec<Vec<u8>>, WriteError> {
    let mut w = Writer {
        first,
        bodies: vec![Vec::new()],
    };
    let top = match value {
        Cos::Indirect(inner) => inner,
        other => other,
    };
    let mut body = Vec::new();
    w.body(top, &mut body, 0, true)?;
    if let Some(slot) = w.bodies.first_mut() {
        *slot = body;
    }
    Ok(w.bodies)
}

/// The objects of one file and its version, before the xref is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Object bodies numbered from 1; object 1 is the root.
    pub objects: Vec<Vec<u8>>,
    /// The number of the sample's own object (1 for [`ROOT_OBJECT`], else 3).
    pub sample: usize,
}

/// Lays out `value`, a sample of `object`: object 1 when `object` is [`ROOT_OBJECT`], else a
/// catalog (1) and an empty page tree (2) and the sample from 3.
pub fn layout(object: &str, value: &Cos) -> Result<Layout, WriteError> {
    if object == ROOT_OBJECT {
        return Ok(Layout {
            objects: objects(value, 1)?,
            sample: 1,
        });
    }
    let mut all = vec![CATALOG.to_vec(), PAGES.to_vec()];
    all.extend(objects(value, 3)?);
    Ok(Layout {
        objects: all,
        sample: 3,
    })
}

/// A one-revision file of `layout` (§7.5): the header `%PDF-<version>` and the binary comment,
/// then the objects, xref table and trailer as jpdf-testgen writes them.
pub fn file(layout: &Layout, version: Version) -> Vec<u8> {
    let mut out = format!("%PDF-{version}\n").into_bytes();
    out.extend_from_slice(b"%\xE2\xE3\xCF\xD3\n");
    let bodies: Vec<&[u8]> = layout.objects.iter().map(Vec::as_slice).collect();
    jpdf_testgen::write_revision(
        &mut out,
        &jpdf_testgen::Revision {
            first_num: 1,
            objects: &bodies,
            size: bodies.len().saturating_add(1),
            prev: None,
            trailer_extra: b"",
        },
    );
    out
}

/// One written sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub object: String,
    pub label: Label,
    /// Its position in [`samples::Samples::samples`] (0 is the minimal sample when generated).
    pub index: usize,
    pub layout: Layout,
}

/// Every sample of every object at `opts`, laid out (objects in name order, samples in
/// generation order), and each sample that couldn't be written, with the reason. Objects
/// [`samples::generate`] can't build are left out, as it reports them.
pub fn write_all(model: &Model, opts: &Options) -> (Vec<Written>, Vec<(String, Label, String)>) {
    let mut written = Vec::new();
    let mut failed = Vec::new();
    for name in model.objects.keys() {
        let Ok(generated) = samples::generate(model, name, opts) else {
            continue;
        };
        for (index, sample) in generated.samples.into_iter().enumerate() {
            match layout(name, &sample.value) {
                Ok(layout) => written.push(Written {
                    object: name.clone(),
                    label: sample.label,
                    index,
                    layout,
                }),
                Err(e) => failed.push((name.clone(), sample.label, e.to_string())),
            }
        }
    }
    (written, failed)
}

/// Writes every sample at `opts` as `<out>/<Object>-<index>.pdf` (index as in [`Written`]) and
/// `<out>/index.tsv` (`file`, `object`, `label` columns, one row per file, in file order), and
/// returns the number of files. `out` must not exist; its parent is created if missing. Nothing
/// is written when a sample can't be written strictly.
pub fn write_dir(model: &Model, opts: &Options, out: &Path) -> Result<usize, Error> {
    let io = |path: &Path| {
        let path = path.display().to_string();
        move |source| Error::Io { path, source }
    };
    if out.symlink_metadata().is_ok() {
        return Err(Error::Pdf(format!(
            "{} exists; delete it first",
            out.display()
        )));
    }
    let (written, failed) = write_all(model, opts);
    if let Some((object, label, e)) = failed.first() {
        return Err(Error::Pdf(format!(
            "{object} ({label}): {e}; {} sample(s) can't be written",
            failed.len()
        )));
    }
    // The parser allows only `[A-Za-z0-9_]+` object names; a hand-built model may not.
    if let Some(w) = written.iter().find(|w| !crate::parse::is_ident(&w.object)) {
        return Err(Error::Pdf(format!("{:?} is not a file name", w.object)));
    }
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(io(parent))?;
    }
    // `create_dir` fails on a path that appeared since the check, so nothing is written into it.
    std::fs::create_dir(out).map_err(io(out))?;
    let mut index = String::from("file\tobject\tlabel\n");
    for w in &written {
        let name = format!("{}-{}.pdf", w.object, w.index);
        let path = out.join(&name);
        std::fs::write(&path, file(&w.layout, opts.version)).map_err(io(&path))?;
        index.push_str(&format!(
            "{name}\t{}\t{}\n",
            w.object,
            index_label(&w.label)
        ));
    }
    let path = out.join("index.tsv");
    std::fs::write(&path, index).map_err(io(&path))?;
    Ok(written.len())
}

/// A label as `index.tsv` writes it: its control characters become spaces, so each row stays
/// one line of 3 fields.
fn index_label(label: &Label) -> String {
    label
        .to_string()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Fuzz seeds for the `engine_objects` chunk format (`jpdf_testgen::to_fuzz_chunks`): the
/// minimal and full sample of every object at `opts`, named `arlington-<Object>-<label>.bin`,
/// leaving out a layout over `jpdf_testgen::MAX_FUZZ_OBJECTS` objects, a seed over
/// [`MAX_SEED_BYTES`] and a seed equal to an earlier one.
pub fn seeds(model: &Model, opts: &Options) -> Vec<(String, Vec<u8>)> {
    seeds_of(write_all(model, opts).0)
}

/// [`seeds`] of these written samples, in their order.
fn seeds_of(written: Vec<Written>) -> Vec<(String, Vec<u8>)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for w in written {
        let label = match w.label {
            Label::Minimal => "minimal",
            Label::Full => "full",
            _ => continue,
        };
        if w.layout.objects.len() > jpdf_testgen::MAX_FUZZ_OBJECTS {
            continue;
        }
        let bodies: Vec<&[u8]> = w.layout.objects.iter().map(Vec::as_slice).collect();
        let bytes = jpdf_testgen::to_fuzz_chunks(b"", &bodies);
        if bytes.len() > MAX_SEED_BYTES || !seen.insert(bytes.clone()) {
            continue;
        }
        out.push((format!("arlington-{}-{label}.bin", w.object), bytes));
    }
    out
}

struct Writer {
    first: usize,
    /// Bodies by number minus `first`; slot 0 is filled last by [`objects`].
    bodies: Vec<Vec<u8>>,
}

impl Writer {
    /// Writes `value` into `out` at nesting `depth`; `own` when it is an object's whole body,
    /// the only place a stream is written in full.
    fn body(
        &mut self,
        value: &Cos,
        out: &mut Vec<u8>,
        depth: usize,
        own: bool,
    ) -> Result<(), WriteError> {
        if depth > MAX_NESTING {
            return Err(WriteError::TooDeep);
        }
        let next = depth.saturating_add(1);
        match value {
            Cos::Null => out.extend_from_slice(b"null"),
            Cos::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
            Cos::Number(d) => number(*d, out),
            Cos::Name(n) => name(n, out)?,
            Cos::String(s) => string(s, out),
            Cos::Array(items) => {
                out.push(b'[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(b' ');
                    }
                    self.body(item, out, next, false)?;
                }
                out.push(b']');
            }
            Cos::Dict(entries) => self.dict(entries, out, next)?,
            Cos::Stream(entries) if own => {
                self.dict(entries, out, next)?;
                // Empty data: `stream`, its EOL, no bytes, the EOL before `endstream` (§7.3.8.1).
                out.extend_from_slice(b"\nstream\n\nendstream");
            }
            Cos::Stream(_) => self.indirect(value, out, next)?,
            Cos::Indirect(inner) => self.indirect(inner, out, next)?,
        }
        Ok(())
    }

    fn dict(
        &mut self,
        entries: &[(String, Cos)],
        out: &mut Vec<u8>,
        depth: usize,
    ) -> Result<(), WriteError> {
        let mut keys = BTreeSet::new();
        out.extend_from_slice(b"<<");
        for (key, value) in entries {
            if !keys.insert(key.as_str()) {
                return Err(WriteError::DuplicateKey(key.clone()));
            }
            out.push(b' ');
            name(key, out)?;
            out.push(b' ');
            self.body(value, out, depth, false)?;
        }
        out.extend_from_slice(b" >>");
        Ok(())
    }

    /// Writes `inner` as the next object and `N 0 R` into `out` (§7.3.10).
    fn indirect(&mut self, inner: &Cos, out: &mut Vec<u8>, depth: usize) -> Result<(), WriteError> {
        let slot = self.bodies.len();
        self.bodies.push(Vec::new());
        let mut body = Vec::new();
        // Nesting counts on through indirect objects, so the recursion stays bounded.
        self.body(inner, &mut body, depth, true)?;
        if let Some(b) = self.bodies.get_mut(slot) {
            *b = body;
        }
        // Writing into a Vec cannot fail.
        let _ = write!(out, "{} 0 R", self.first.saturating_add(slot));
        Ok(())
    }
}

/// An integer, or a real with a decimal point and no exponent (§7.3.3).
fn number(d: Decimal, out: &mut Vec<u8>) {
    if d.mantissa < 0 {
        out.push(b'-');
    }
    let digits = d.mantissa.unsigned_abs().to_string();
    let scale = usize::from(d.scale);
    if scale == 0 {
        out.extend_from_slice(digits.as_bytes());
        return;
    }
    // At least one digit before the point: pad with zeros to `scale + 1` digits.
    let width = scale.saturating_add(1);
    let padded = format!("{digits:0>width$}");
    let (int, frac) = padded.split_at(padded.len().saturating_sub(scale));
    out.extend_from_slice(int.as_bytes());
    out.push(b'.');
    out.extend_from_slice(frac.as_bytes());
}

/// `/` and the name's bytes, `#xx` for every byte outside `!`–`~`, `#` and the delimiters
/// (§7.3.5). A NUL byte can't be written.
fn name(n: &str, out: &mut Vec<u8>) -> Result<(), WriteError> {
    out.push(b'/');
    for b in n.bytes() {
        if b == 0 {
            return Err(WriteError::NulInName(n.into()));
        }
        if (b'!'..=b'~').contains(&b) && !b"#()<>[]{}/%".contains(&b) {
            out.push(b);
        } else {
            let _ = write!(out, "#{b:02X}");
        }
    }
    Ok(())
}

/// A literal string (§7.3.4.2): `\`, `(` and `)` escaped, every byte outside space–`~` as a
/// three-digit octal escape, so no end of line is read back changed.
fn string(s: &[u8], out: &mut Vec<u8>) {
    out.push(b'(');
    for &b in s {
        match b {
            b'\\' | b'(' | b')' => out.extend_from_slice(&[b'\\', b]),
            b' '..=b'~' => out.push(b),
            _ => {
                let _ = write!(out, "\\{b:03o}");
            }
        }
    }
    out.push(b')');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Cos {
        Cos::Number(Decimal::parse(s).unwrap_or(Decimal {
            mantissa: 0,
            scale: 0,
        }))
    }

    fn one(value: &Cos) -> String {
        let bodies = objects(value, 1).unwrap_or_default();
        String::from_utf8_lossy(bodies.first().map_or(&[][..], Vec::as_slice)).into_owned()
    }

    #[test]
    fn numbers() {
        for (text, want) in [
            ("0", "0"),
            ("7", "7"),
            ("-7", "-7"),
            ("0.5", "0.5"),
            ("-0.05", "-0.05"),
            ("12.340", "12.340"),
            ("0.000", "0.000"),
            ("-1.5", "-1.5"),
        ] {
            assert_eq!(one(&n(text)), want, "{text}");
        }
        // A scale past what `Decimal::parse` makes still writes no exponent.
        let tiny = Cos::Number(Decimal {
            mantissa: -3,
            scale: 25,
        });
        assert_eq!(one(&tiny), format!("-0.{}3", "0".repeat(24)));
        let min = Cos::Number(Decimal {
            mantissa: i64::MIN,
            scale: 0,
        });
        assert_eq!(one(&min), i64::MIN.to_string());
    }

    #[test]
    fn names() {
        let cases = "Type:/Type :/ A#B:/A#23B A(B):/A#28B#29 a/b:/a#2Fb x%y:/x#25y ~!:/~! ";
        for case in cases.split(' ') {
            let Some((text, want)) = case.split_once(':') else {
                continue;
            };
            assert_eq!(one(&Cos::Name(text.into())), want, "{text}");
        }
        for (text, want) in [
            ("a b", "/a#20b"),
            ("[]{}<>", "/#5B#5D#7B#7D#3C#3E"),
            ("\u{7f}", "/#7F"),
            ("é", "/#C3#A9"),
            ("\t", "/#09"),
        ] {
            assert_eq!(one(&Cos::Name(text.into())), want, "{text:?}");
        }
        assert_eq!(
            objects(&Cos::Name("a\0b".into()), 1),
            Err(WriteError::NulInName("a\0b".into()))
        );
        let in_key = Cos::Dict(vec![("\0".into(), Cos::Null)]);
        assert_eq!(objects(&in_key, 1), Err(WriteError::NulInName("\0".into())));
    }

    #[test]
    fn strings() {
        for (bytes, want) in [
            (&b""[..], "()"),
            (b"jpdf", "(jpdf)"),
            (b"a(b)c\\", "(a\\(b\\)c\\\\)"),
            (b"\r\n\t\0", "(\\015\\012\\011\\000)"),
            (b" ~\x7f\xff", "( ~\\177\\377)"),
        ] {
            assert_eq!(one(&Cos::String(bytes.to_vec())), want, "{bytes:?}");
        }
    }

    #[test]
    fn containers_and_indirect_objects() {
        let value = Cos::Dict(vec![
            (
                "A".into(),
                Cos::Array(vec![Cos::Null, Cos::Bool(true), n("1")]),
            ),
            ("B".into(), Cos::Indirect(Box::new(Cos::Bool(false)))),
            ("C".into(), Cos::Stream(vec![("Length".into(), n("0"))])),
            (
                "D".into(),
                Cos::Indirect(Box::new(Cos::Array(vec![Cos::Indirect(Box::new(
                    Cos::Null,
                ))]))),
            ),
            ("E".into(), Cos::Dict(vec![])),
            ("F".into(), Cos::Array(vec![])),
        ]);
        let bodies = objects(&value, 5).unwrap_or_default();
        let text: Vec<String> = bodies
            .iter()
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .collect();
        assert_eq!(
            text,
            [
                "<< /A [null true 1] /B 6 0 R /C 7 0 R /D 8 0 R /E << >> /F [] >>",
                "false",
                "<< /Length 0 >>\nstream\n\nendstream",
                "[9 0 R]",
                "null",
            ]
        );
        // The top-level indirect wrapper and a top-level stream are the object itself.
        let top = Cos::Indirect(Box::new(Cos::Stream(vec![])));
        assert_eq!(one(&top), "<< >>\nstream\n\nendstream");
        assert_eq!(
            objects(
                &Cos::Indirect(Box::new(Cos::Indirect(Box::new(Cos::Null)))),
                1
            ),
            Ok(vec![b"2 0 R".to_vec(), b"null".to_vec()])
        );
    }

    #[test]
    fn duplicate_keys_are_refused() {
        let dup = Cos::Dict(vec![("A".into(), Cos::Null), ("A".into(), Cos::Null)]);
        assert_eq!(objects(&dup, 1), Err(WriteError::DuplicateKey("A".into())));
        let nested = Cos::Stream(vec![(
            "K".into(),
            Cos::Dict(vec![("B".into(), Cos::Null), ("B".into(), Cos::Null)]),
        )]);
        assert_eq!(
            objects(&nested, 1),
            Err(WriteError::DuplicateKey("B".into()))
        );
        // The same key in two dictionaries is fine.
        let two = Cos::Array(vec![
            Cos::Dict(vec![("A".into(), Cos::Null)]),
            Cos::Dict(vec![("A".into(), Cos::Null)]),
        ]);
        assert_eq!(one(&two), "[<< /A null >> << /A null >>]");
    }

    fn nested(levels: usize, wrap: fn(Cos) -> Cos) -> Cos {
        (0..levels).fold(Cos::Null, |inner, _| wrap(inner))
    }

    #[test]
    fn nesting_is_capped() {
        let array = |c| Cos::Array(vec![c]);
        let dict = |c| Cos::Dict(vec![("K".into(), c)]);
        let indirect = |c| Cos::Indirect(Box::new(c));
        // The top value is depth 0, so MAX_NESTING wrappers put the null at the cap; a
        // top-level indirect wrapper is the object itself and adds no level.
        for (wrap, top) in [(array as fn(Cos) -> Cos, 0), (dict, 0), (indirect, 1)] {
            assert!(objects(&nested(MAX_NESTING + top, wrap), 1).is_ok());
            assert_eq!(
                objects(&nested(MAX_NESTING + top + 1, wrap), 1),
                Err(WriteError::TooDeep)
            );
        }
    }

    fn written(label: Label, objects: Vec<Vec<u8>>) -> Written {
        Written {
            object: "X".into(),
            label,
            index: 0,
            layout: Layout { objects, sample: 1 },
        }
    }

    #[test]
    fn seed_caps_at_their_boundaries() {
        let max = jpdf_testgen::MAX_FUZZ_OBJECTS;
        // Each body is one byte after its separator: n objects make a 2n-byte seed.
        let at = written(Label::Minimal, vec![b"1".to_vec(); max]);
        let past = written(Label::Full, vec![b"2".to_vec(); max + 1]);
        let got = seeds_of(vec![at, past]);
        assert_eq!(got.len(), 1);
        assert_eq!(
            got.first().map(|s| s.0.as_str()),
            Some("arlington-X-minimal.bin")
        );
        // One body of 4095 bytes is a 4096-byte seed; 4096 bytes is one past.
        let at = written(Label::Minimal, vec![vec![b'a'; MAX_SEED_BYTES - 1]]);
        let past = written(Label::Full, vec![vec![b'b'; MAX_SEED_BYTES]]);
        let got = seeds_of(vec![at, past]);
        assert_eq!(got.len(), 1);
        assert_eq!(got.first().map(|s| s.1.len()), Some(MAX_SEED_BYTES));
        // Variants are never seeds, and an equal seed is kept once, under the first name.
        let got = seeds_of(vec![
            written(Label::MissingRequired("K".into()), vec![b"3".to_vec()]),
            written(Label::Minimal, vec![b"4".to_vec()]),
            written(Label::Full, vec![b"4".to_vec()]),
        ]);
        assert_eq!(
            got,
            [("arlington-X-minimal.bin".to_owned(), b"\xFF4".to_vec())]
        );
    }

    #[test]
    fn index_labels_have_no_control_characters() {
        let label = Label::OutsideValues {
            key: "K".into(),
            value: "a\tb\nc\u{7f}".into(),
        };
        assert_eq!(index_label(&label), "K: outside possible values a b c ");
        assert_eq!(index_label(&Label::Full), "full");
    }

    #[test]
    fn layouts() {
        let catalog = layout(ROOT_OBJECT, &Cos::Dict(vec![])).unwrap_or_else(|_| Layout {
            objects: vec![],
            sample: 0,
        });
        assert_eq!(catalog.objects, vec![b"<< >>".to_vec()]);
        assert_eq!(catalog.sample, 1);
        let other = layout("Font", &Cos::Indirect(Box::new(Cos::Bool(true)))).ok();
        assert_eq!(
            other,
            Some(Layout {
                objects: vec![CATALOG.to_vec(), PAGES.to_vec(), b"true".to_vec()],
                sample: 3,
            })
        );
        let file = file(
            &other.unwrap_or_else(|| catalog.clone()),
            Version { major: 2, minor: 0 },
        );
        assert!(file.starts_with(b"%PDF-2.0\n%\xE2\xE3\xCF\xD3\n1 0 obj\n"));
        assert!(file.ends_with(b"%%EOF\n"));
    }
}
