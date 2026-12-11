//! Tests of `build`'s archive sample: its plan, pins and member reads (specs/tooling/corpus.md
//! item 10, "Tests"). Archives are written byte by byte here and served from memory;
//! signatures are literal bytes.

use super::*;
use crate::build::Row;
use crate::sources::{Layout, REGRESS_ARCHIVES};

static SCRATCH: AtomicUsize = AtomicUsize::new(0);

/// A new empty directory for one test's cache, outside the repository.
pub(crate) fn scratch(name: &str) -> std::path::PathBuf {
    let n = SCRATCH.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("jpdf-corpus-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// [`sample`] on a fresh cache with no deadline, which always gives [`Sampled::Done`].
fn fresh(
    r: &dyn Ranges,
    sources: &[ArchiveSource],
    pins: Option<&[Pin]>,
    jobs: usize,
) -> Result<(Vec<Group>, Vec<Pin>), Error> {
    let cache = scratch("fresh");
    let store = Store::open(&cache, "regress").unwrap();
    let got = sample(r, sources, pins, jobs, &store, None);
    drop(store);
    std::fs::remove_dir_all(&cache).unwrap();
    match got? {
        Sampled::Done(g, p) => Ok((g, p)),
        Sampled::Partial { .. } => panic!("no deadline, but partial"),
    }
}

const BASE: &str = "https://digitalcorpora.s3.amazonaws.com/corpora/files/govdocs1/zipfiles/";

fn add(a: usize, b: usize) -> usize {
    a.checked_add(b).unwrap()
}

fn sub(a: usize, b: usize) -> usize {
    a.checked_sub(b).unwrap()
}

fn w(n: usize) -> u64 {
    u64::try_from(n).unwrap()
}

fn n(x: u64) -> usize {
    usize::try_from(x).unwrap()
}

/// A member as written: `deflate` wraps the bytes in stored deflate blocks (a valid raw
/// stream of method 8); `size` overrides the declared size and `raw` the compressed bytes.
struct M {
    name: &'static str,
    data: Vec<u8>,
    deflate: bool,
    size: Option<usize>,
    raw: Option<Vec<u8>>,
}

fn stored(name: &'static str, data: &[u8]) -> M {
    M {
        name,
        data: data.to_vec(),
        deflate: false,
        size: None,
        raw: None,
    }
}

fn deflated(name: &'static str, data: &[u8]) -> M {
    M {
        deflate: true,
        ..stored(name, data)
    }
}

fn p16(b: &mut Vec<u8>, v: usize) {
    b.extend_from_slice(&u16::try_from(v).unwrap().to_le_bytes());
}

fn p32(b: &mut Vec<u8>, v: usize) {
    b.extend_from_slice(&u32::try_from(v).unwrap().to_le_bytes());
}

/// The member's compressed bytes: `raw`, the data, or stored deflate blocks of at most
/// 65 535 bytes holding it, the last one final.
fn body(m: &M) -> Vec<u8> {
    if let Some(raw) = &m.raw {
        return raw.clone();
    }
    if !m.deflate {
        return m.data.clone();
    }
    let mut d = Vec::new();
    let chunks: Vec<&[u8]> = m.data.chunks(65_535).collect();
    for (i, c) in chunks.iter().enumerate() {
        let [lo, hi] = u16::try_from(c.len()).unwrap().to_le_bytes();
        let last = u8::from(add(i, 1) == chunks.len());
        d.extend_from_slice(&[last, lo, hi, !lo, !hi]);
        d.extend_from_slice(c);
    }
    d
}

/// The fields a local header and a central-directory entry share, from the version needed
/// to the extra field's length.
fn fields(b: &mut Vec<u8>, m: &M, csize: usize) {
    p16(b, 20);
    p16(b, 0); // flags
    p16(b, if m.deflate { 8 } else { 0 });
    p32(b, 0); // time, date
    p32(b, usize::try_from(crc32(&m.data)).unwrap());
    p32(b, csize);
    p32(b, m.size.unwrap_or(m.data.len()));
    p16(b, m.name.len());
    p16(b, 0); // extra
}

/// Writes the members, the central directory and the end record with a `comment`-byte
/// comment.
fn archive(members: &[M], comment: usize) -> Vec<u8> {
    let mut b = Vec::new();
    let mut at = Vec::new();
    for m in members {
        at.push(b.len());
        let data = body(m);
        b.extend_from_slice(b"PK\x03\x04");
        fields(&mut b, m, data.len());
        b.extend_from_slice(m.name.as_bytes());
        b.extend_from_slice(&data);
    }
    let cd = b.len();
    for (m, h) in members.iter().zip(&at) {
        b.extend_from_slice(b"PK\x01\x02");
        p16(&mut b, 20); // made by
        fields(&mut b, m, body(m).len());
        p16(&mut b, 0); // comment
        p16(&mut b, 0); // start disk
        p16(&mut b, 0); // internal attributes
        p32(&mut b, 0); // external attributes
        p32(&mut b, *h);
        b.extend_from_slice(m.name.as_bytes());
    }
    let end = b.len();
    b.extend_from_slice(b"PK\x05\x06");
    p32(&mut b, 0);
    p16(&mut b, members.len());
    p16(&mut b, members.len());
    p32(&mut b, sub(end, cd));
    p32(&mut b, cd);
    p16(&mut b, comment);
    b.resize(add(b.len(), comment), b'c');
    b
}

/// Archives served from memory; every request is logged as `(url, start, len)`, with
/// `len` 0 for a length request.
#[derive(Default)]
struct Served {
    files: HashMap<String, Vec<u8>>,
    log: Mutex<Vec<(String, u64, u64)>>,
    /// A read asked at the key is served from the value: a host answering the wrong range.
    moved: HashMap<u64, u64>,
    /// A read asked at the key is answered with the value: a host serving older bytes.
    answers: HashMap<u64, Vec<u8>>,
}

impl Served {
    fn log(&self) -> Vec<(String, u64, u64)> {
        let mut l = self.log.lock().unwrap().clone();
        l.sort();
        l
    }

    fn len(&self, url: &str) -> u64 {
        w(self.files[url].len())
    }
}

impl Ranges for Served {
    fn length(&self, url: &str) -> Result<u64, String> {
        self.log.lock().unwrap().push((url.to_string(), 0, 0));
        let f = self.files.get(url).ok_or("HTTP 404")?;
        Ok(w(f.len()))
    }

    fn read(&self, url: &str, start: u64, len: u64) -> Result<Vec<u8>, String> {
        self.log.lock().unwrap().push((url.to_string(), start, len));
        let f = self.files.get(url).ok_or("HTTP 404")?;
        if let Some(b) = self.answers.get(&start) {
            return Ok(b.clone());
        }
        let (s, l) = (n(*self.moved.get(&start).unwrap_or(&start)), n(len));
        f.get(s..add(s, l))
            .map(<[u8]>::to_vec)
            .ok_or_else(|| "HTTP 416".into())
    }
}

/// A GovDocs1-like set of `archives` archives, every one sampled, even file numbers taken.
fn source(archives: u32) -> ArchiveSource {
    ArchiveSource {
        name: "gov",
        base: BASE,
        layout: Layout::GovDocs1,
        archives,
        first: 0,
        end: archives,
        every: 1,
        except_every: 0,
        modulus: 2,
        license: "test terms",
    }
}

fn url(n: &str) -> String {
    format!("{BASE}{n}.zip")
}

/// Two archives: `000.zip` with one member of each fate, `001.zip` with one member.
fn two_archives() -> Served {
    let mut big = deflated("000/000008.pdf", b"declared too large");
    big.size = Some(add(n(MAX_MEMBER_BYTES), 1));
    let first = archive(
        &[
            stored("000/000002.pdf", b"%PDF-1.4 two"),
            stored("000/000003.pdf", b"%PDF-1.4 odd: not sampled"),
            deflated("000/000004.PDF", b"%PDF-1.7 four, deflated"),
            stored("000/000006.html", b"<html>"),
            stored("000/", b""),
            big,
        ],
        0,
    );
    let second = archive(&[stored("001/000010.pdf", b"%PDF-1.4 two")], 0);
    let mut s = Served::default();
    s.files.insert(url("000"), first);
    s.files.insert(url("001"), second);
    s
}

/// The names of the planned members, per archive.
fn names(planned: &[Planned]) -> Vec<Vec<&str>> {
    planned
        .iter()
        .map(|p| p.members.iter().map(|e| e.name.as_str()).collect())
        .collect()
}

/// The pins a plan took from the host, as if read from lines `first`, `first + 1`, … of the
/// pins file.
fn pins_of(planned: &[Planned], first: usize) -> Vec<Pin> {
    planned
        .iter()
        .enumerate()
        .map(|(i, p)| Pin {
            line: add(first, i),
            ..p.pin.clone()
        })
        .collect()
}

#[test]
fn plans_the_sample_and_takes_the_pins() {
    let s = two_archives();
    let planned = plan_sample(&s, &[source(2)], None, 3).unwrap();
    assert_eq!(
        names(&planned),
        [
            vec!["000/000002.pdf", "000/000004.PDF"],
            vec!["001/000010.pdf"]
        ]
    );
    let urls: Vec<_> = planned.iter().map(|p| (p.source, p.url.clone())).collect();
    assert_eq!(urls, [(0, url("000")), (0, url("001"))]);
    let counts = source_counts(&[source(2)], &planned);
    assert_eq!(
        counts[0].header_tail(&source(2)),
        " archives=2 every=1 of=2 modulus=2 sampled=3 too_large=1 other=1 skipped: directory=1 \
         encrypted=0 data_descriptor=0 flags=0 method=0 name=0 empty=0 license: test terms"
    );
    let (l0, l1) = (s.len(&url("000")), s.len(&url("001")));
    let lengths: Vec<_> = planned
        .iter()
        .map(|p| (p.pin.url.clone(), p.pin.length))
        .collect();
    assert_eq!(lengths, [(url("000"), l0), (url("001"), l1)]);
    // Per archive: its length and its whole tail (both archives are short); no member is read.
    let mut want = vec![
        (url("000"), 0, 0),
        (url("000"), 0, l0),
        (url("001"), 0, 0),
        (url("001"), 0, l1),
    ];
    want.sort();
    assert_eq!(s.log(), want);
    // The pin is the blob id of the bytes from the central directory (the six entries) to
    // the end (the 22-byte end record); a second run against the pins plans the same.
    let a0 = &s.files[&url("000")];
    let names = 14 + 14 + 14 + 15 + 4 + 14;
    let end = &a0[sub(a0.len(), add(22, add(6 * 46, names)))..];
    assert_eq!(&end[..4], b"PK\x01\x02");
    assert_eq!(planned[0].pin.end_blob, git_blob_id(end));
    let pins = pins_of(&planned, 5);
    let again = plan_sample(&s, &[source(2)], Some(&pins), 1).unwrap();
    assert_eq!(again, planned);
}

#[test]
fn size_bounds_are_exact() {
    // Declared sizes (planning reads no member): `size` exactly 16 MiB and `csize` exactly
    // 16 MiB + 64 KiB are sampled; one past either is counted too large.
    let mut at_size = deflated("000/000002.pdf", b"x");
    at_size.size = Some(n(MAX_MEMBER_BYTES));
    let mut over_size = deflated("000/000004.pdf", b"x");
    over_size.size = Some(add(n(MAX_MEMBER_BYTES), 1));
    let mut at_csize = deflated("000/000006.pdf", b"x");
    at_csize.raw = Some(vec![0; n(MAX_MEMBER_CSIZE)]);
    let mut over_csize = deflated("000/000008.pdf", b"x");
    over_csize.raw = Some(vec![0; add(n(MAX_MEMBER_CSIZE), 1)]);
    let a = archive(&[at_size, over_size, at_csize, over_csize], 0);
    let mut s = Served::default();
    s.files.insert(url("000"), a);
    let planned = plan_sample(&s, &[source(1)], None, 2).unwrap();
    assert_eq!(names(&planned), [vec!["000/000002.pdf", "000/000006.pdf"]]);
    let c = planned[0].counts;
    assert_eq!((c.sampled, c.too_large), (2, 2));
}

#[test]
fn a_member_moved_into_the_comment_bytes_fails_the_pin() {
    // Four comment bytes become a local extra field: same length, same directory entries, but
    // the member's data and the directory move by 4 (the end record's offset changes).
    let a = archive(&[stored("000/000002.pdf", b"%PDF-1.4 two")], 4);
    let mut b = a[..44].to_vec();
    b[28] = 4; // local extra field length
    b.extend_from_slice(&[0xEE; 4]);
    b.extend_from_slice(&a[44..sub(a.len(), 4)]);
    let rec = sub(b.len(), 22);
    let cd = u32::from_le_bytes(b[add(rec, 16)..add(rec, 20)].try_into().unwrap());
    b[add(rec, 16)..add(rec, 20)].copy_from_slice(&cd.checked_add(4).unwrap().to_le_bytes());
    b[add(rec, 20)] = 0; // no comment
    assert_eq!(a.len(), b.len());
    let mut s = Served::default();
    s.files.insert(url("000"), b.clone());
    let moved = plan_sample(&s, &[source(1)], None, 1).unwrap();
    assert_eq!(moved[0].eocd.cd_offset, 60);
    s.files.insert(url("000"), a);
    let pins = pins_of(&plan_sample(&s, &[source(1)], None, 1).unwrap(), 5);
    s.files.insert(url("000"), b);
    let e = plan_sample(&s, &[source(1)], Some(&pins), 1)
        .unwrap_err()
        .to_string();
    assert_eq!(
        e,
        format!(
            "build: {}: central directory and end record blob id is {}, not the pinned one \
             ({PINS_REL}:5)",
            url("000"),
            moved[0].pin.end_blob
        )
    );
}

#[test]
fn pins_must_match_and_cover_exactly_the_sample() {
    let s = two_archives();
    let pins = pins_of(&plan_sample(&s, &[source(2)], None, 2).unwrap(), 5);
    let run = |p: &[Pin]| {
        plan_sample(&s, &[source(2)], Some(p), 2)
            .map(drop)
            .unwrap_err()
            .to_string()
    };
    // Each error names the pins file's line, never the pinned value (ADR 0044 clause 4).
    let mut longer = pins.clone();
    longer[1].length = longer[1].length.checked_add(1).unwrap();
    assert_eq!(
        run(&longer),
        format!(
            "build: {}: length is {}, not the pinned length ({PINS_REL}:6)",
            url("001"),
            pins[1].length
        )
    );
    let mut other = pins.clone();
    other[0].end_blob = "0".repeat(40);
    assert_eq!(
        run(&other),
        format!(
            "build: {}: central directory and end record blob id is {}, not the pinned one \
             ({PINS_REL}:5)",
            url("000"),
            pins[0].end_blob
        )
    );
    assert_eq!(
        run(&pins[..1]),
        format!("build: {}: not pinned (--repin records it)", url("001"))
    );
    let mut extra = pins.clone();
    extra.push(Pin {
        url: url("002"),
        line: 7,
        ..pins[0].clone()
    });
    assert_eq!(
        run(&extra),
        format!("build: {PINS_REL}:7: pinned but not sampled")
    );
    // Matching pins in another order pass.
    let mut swapped = pins.clone();
    swapped.reverse();
    assert!(plan_sample(&s, &[source(2)], Some(&swapped), 2).is_ok());
}

#[test]
fn a_central_directory_outside_the_tail_is_read_by_range() {
    let a = archive(&[stored("000/000002.pdf", b"%PDF-1.4 two")], 65_535);
    let len = w(a.len());
    let mut s = Served::default();
    s.files.insert(url("000"), a);
    let planned = plan_sample(&s, &[source(1)], None, 1).unwrap();
    assert_eq!(names(&planned), [vec!["000/000002.pdf"]]);
    assert_eq!(planned[0].pin.length, len);
    let log = s.log();
    let tail_start = len.checked_sub(TAIL_LEN).unwrap();
    assert!(log.contains(&(url("000"), tail_start, TAIL_LEN)), "{log:?}");
    // The directory (one 46-byte entry and its 14-byte name, right after the 56-byte member),
    // read through the end record and the comment.
    assert!(log.contains(&(url("000"), 56, 60 + 22 + 65_535)), "{log:?}");
    assert_eq!(log.len(), 3, "{log:?}");
    // The pin covers the directory, the end record and the whole comment: changing one
    // comment byte, nothing else, fails a pinned plan.
    let a = &s.files[&url("000")];
    assert_eq!(planned[0].pin.end_blob, git_blob_id(&a[56..]));
    let mut b = a.clone();
    let last = sub(b.len(), 1);
    b[last] = b'd';
    s.files.insert(url("000"), b);
    let pins = pins_of(&planned, 5);
    let e = plan_sample(&s, &[source(1)], Some(&pins), 1)
        .unwrap_err()
        .to_string();
    assert!(e.contains("end record blob id is"), "{e}");
}

#[test]
fn the_member_cap_is_charged_while_planning() {
    // Six archives of distinct even-numbered members (34 000 entries of 60 bytes fit a
    // directory under 2 MiB): 200 000 sampled in all are planned. With one more, and two more
    // archives after them, one job fails at the sixth archive's plan: only the first six
    // archives' lengths, tails and directories are requested, no later archive.
    let names: Vec<&'static str> = (0..200_001u32)
        .map(|i| {
            &*Box::leak(
                format!("000/{:06}.pdf", i.checked_mul(2).unwrap() % 1_000_000).into_boxed_str(),
            )
        })
        .collect();
    for (total, ok) in [(200_000, true), (200_001, false)] {
        let mut s = Served::default();
        for (k, chunk) in names[..total].chunks(34_000).enumerate() {
            let ms: Vec<M> = chunk.iter().map(|nm| stored(nm, b"%")).collect();
            s.files.insert(url(&format!("{k:03}")), archive(&ms, 0));
        }
        if ok {
            let planned = plan_sample(&s, &[source(6)], None, 4).unwrap();
            let members: usize = planned.iter().map(|p| p.members.len()).sum();
            assert_eq!(members, total);
        } else {
            for k in ["006", "007"] {
                let last = archive(&[stored("000/999998.pdf", b"%")], 0);
                s.files.insert(url(k), last);
            }
            let got = plan_sample(&s, &[source(8)], None, 1);
            let e = got.unwrap_err().to_string();
            assert!(
                e.contains("200001 members sampled, more than a manifest holds"),
                "{e}"
            );
            let log = s.log();
            assert_eq!(log.len(), 6 * 3, "{} requests", log.len());
            assert!(log.iter().all(|(u, _, _)| u < &url("006")));
        }
    }
}

#[test]
fn a_directory_read_answered_from_another_offset_fails() {
    // The directory read (outside the tail) is answered with bytes of the same length from
    // the archive's start: they don't end with the tail.
    let a = archive(&[stored("000/000002.pdf", b"%PDF-1.4 two")], 65_535);
    let mut s = Served::default();
    s.files.insert(url("000"), a);
    s.moved.insert(56, 0);
    let e = plan_sample(&s, &[source(1)], None, 1)
        .unwrap_err()
        .to_string();
    let want = format!("{}: directory read does not end with the tail", url("000"));
    assert!(e.contains(&want), "{e}");
    // Same end record and comment, but a directory byte the tail also holds differs (the
    // last byte of the entry's name).
    let mut s = Served::default();
    let a = archive(&[stored("000/000002.pdf", b"%PDF-1.4 two")], 65_535);
    let mut older = a[56..].to_vec();
    older[59] = b'X';
    s.files.insert(url("000"), a);
    s.answers.insert(56, older);
    let e = plan_sample(&s, &[source(1)], None, 1)
        .unwrap_err()
        .to_string();
    assert!(e.contains(&want), "{e}");
}

#[test]
fn errors_name_the_archive() {
    // A missing archive, and one the zip reader refuses.
    let mut s = Served::default();
    let e = plan_sample(&s, &[source(1)], None, 1)
        .unwrap_err()
        .to_string();
    assert_eq!(e, format!("build: {}: HTTP 404", url("000")));
    s.files.insert(url("000"), b"not a zip at all".to_vec());
    let e = plan_sample(&s, &[source(1)], None, 1)
        .unwrap_err()
        .to_string();
    assert!(e.starts_with(&format!("build: {}: ", url("000"))), "{e}");
}

#[test]
fn pins_file_round_trips_and_refuses_bad_rows() {
    // write_pins writes four comment lines, so the rows are lines 5 and 6.
    let pins = vec![
        Pin {
            url: url("000"),
            length: 486_762_106,
            end_blob: "a".repeat(40),
            line: 5,
        },
        Pin {
            url: url("010"),
            length: 1,
            end_blob: "0123456789abcdef0123456789abcdef01234567".into(),
            line: 6,
        },
    ];
    assert_eq!(parse_pins(&write_pins(&pins)).unwrap(), pins);
    // Each error is exactly the line and the problem, never the row's text (ADR 0044 clause 4).
    let (u, a) = (url("000"), "a".repeat(40));
    for (bad, want) in [
        (format!("{u}\t5"), "2: expected url<TAB>length<TAB>end_blob"),
        (
            format!("{u}\t5\t{a}\tx"),
            "2: expected url<TAB>length<TAB>end_blob",
        ),
        (format!("{u}\t05\t{a}"), "2: bad length"),
        (format!("{u}\t0\t{a}"), "2: bad length"),
        (format!("{u}\t5\t{}", "A".repeat(40)), "2: bad blob id"),
        (format!("{u}\t5\t{}", "a".repeat(39)), "2: bad blob id"),
        (format!("{u}\t5\t{a}\n{u}\t6\t{a}"), "3: URL pinned twice"),
    ] {
        let e = parse_pins(&format!("# c\n{bad}\n")).unwrap_err();
        assert_eq!(e, format!("{PINS_REL}:{want}"), "{bad:?}");
    }
}

#[test]
fn a_skipped_slot_never_hides_the_recorded_error() {
    let out: Vec<Option<Result<u32, String>>> = vec![None, Some(Err("item 1".into())), Some(Ok(2))];
    assert_eq!(collect(out), Err("item 1".to_string()));
    // Two recorded errors after a skipped slot: the first in item order.
    let out: Vec<Option<Result<u32, String>>> =
        vec![None, Some(Err("item 1".into())), Some(Err("item 2".into()))];
    assert_eq!(collect(out), Err("item 1".to_string()));
    let out: Vec<Option<Result<u32, String>>> = vec![Some(Ok(0)), None];
    assert_eq!(
        collect(out),
        Err("stopped after an earlier error".to_string())
    );
    assert_eq!(
        collect(vec![Some(Ok::<u32, String>(0)), Some(Ok(1))]),
        Ok(vec![0, 1])
    );
}

#[test]
fn sampled_members_are_bounded_by_the_manifest_rows() {
    assert_eq!(check_sampled(MAX_ROWS), Ok(()));
    let e = check_sampled(add(MAX_ROWS, 1)).unwrap_err();
    assert_eq!(
        e,
        "200001 members sampled, more than a manifest holds (200000)"
    );
}

#[test]
fn par_map_keeps_order_and_stops_after_an_error() {
    let items: Vec<u32> = (0..50).collect();
    let doubled: Vec<u32> = items.iter().map(|i| i.checked_mul(2).unwrap()).collect();
    assert_eq!(
        par_map(&items, 4, |i| Ok(i.checked_mul(2).unwrap())).unwrap(),
        doubled
    );
    let started = AtomicUsize::new(0);
    let e = par_map(&items, 1, |i| {
        started.fetch_add(1, Ordering::Relaxed);
        if *i == 3 {
            Err(format!("item {i}"))
        } else {
            Ok(*i)
        }
    });
    assert_eq!(e.unwrap_err(), "item 3");
    assert_eq!(started.load(Ordering::Relaxed), 4);
    // Several workers: the first item fails at once, the others take a while, so most items
    // are claimed after the failure is recorded and never start.
    let started = AtomicUsize::new(0);
    let e = par_map(&items, 4, |i| {
        started.fetch_add(1, Ordering::Relaxed);
        if *i == 0 {
            return Err("item 0".to_string());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        Ok(*i)
    });
    assert_eq!(e.unwrap_err(), "item 0");
    assert!(started.load(Ordering::Relaxed) <= 8, "{started:?}");
}

#[test]
fn archive_names_and_member_numbers() {
    let [gov, safe] = REGRESS_ARCHIVES;
    assert_eq!(gov.sampled().count(), 100);
    assert_eq!(safe.sampled().count(), 100);
    assert_eq!(gov.sampled().last(), Some(990));
    assert_eq!(safe.sampled().last(), Some(7920));
    assert_eq!(gov.archive_url(10), format!("{BASE}010.zip"));
    let sd = "https://digitalcorpora.s3.amazonaws.com/corpora/files/\
              CC-MAIN-2021-31-PDF-UNTRUNCATED/zipfiles/";
    assert_eq!(safe.archive_url(0), format!("{sd}0000-0999/0000.zip"));
    assert_eq!(safe.archive_url(999), format!("{sd}0000-0999/0999.zip"));
    assert_eq!(safe.archive_url(1000), format!("{sd}1000-1999/1000.zip"));
    assert_eq!(safe.archive_url(7920), format!("{sd}7000-7999/7920.zip"));
    assert_eq!(gov.file_number("001/001024.pdf"), Some(1024));
    assert_eq!(gov.file_number("001/001024.PDF"), Some(1024));
    assert_eq!(gov.file_number("000/000000.pdf"), Some(0));
    let refused = "001/001024.html 001/01024.pdf 01/001024.pdf 001001024.pdf 001/0010240.pdf \
                   001/00102a.pdf a/001/001024.pdf 001/001024.pdf.gz 001/001024";
    for name in refused.split(' ') {
        assert_eq!(gov.file_number(name), None, "{name}");
    }
    assert_eq!(safe.file_number("0000458.pdf"), Some(458));
    assert_eq!(safe.file_number("0000458.Pdf"), Some(458));
    for name in "000458.pdf 00004580.pdf 0000/0000458.pdf 0000458.txt +000458.pdf".split(' ') {
        assert_eq!(safe.file_number(name), None, "{name}");
    }
    assert!(gov.takes("001/001023.pdf") && !gov.takes("001/001024.pdf"));
    assert!(gov.takes("000/000000.pdf"));
    assert!(safe.takes("0000013.pdf") && !safe.takes("0000014.pdf"));
    assert!(!safe.takes("0000013.txt"));
}

#[test]
fn two_sources_keep_their_archives_and_counts_apart() {
    // A second set (SafeDocs layout, its own folder) after the first: each planned archive
    // names its source, and each set's header counts only its own archives.
    let safe_base = "https://digitalcorpora.s3.amazonaws.com/corpora/files/safe/zipfiles/";
    let safe = ArchiveSource {
        name: "safe",
        base: safe_base,
        layout: Layout::SafeDocs,
        archives: 1,
        first: 0,
        end: 1,
        every: 1,
        except_every: 0,
        modulus: 3,
        license: "other terms",
    };
    let mut s = two_archives();
    let other = archive(
        &[
            stored("0000003.pdf", b"%PDF-1.4 three"),
            stored("0000004.pdf", b"%PDF-1.4 four: not sampled"),
            stored("0000006.txt", b"text"),
        ],
        0,
    );
    let safe_url = format!("{safe_base}0000-0999/0000.zip");
    s.files.insert(safe_url.clone(), other);
    let sources = [source(2), safe];
    let planned = plan_sample(&s, &sources, None, 4).unwrap();
    let urls: Vec<_> = planned.iter().map(|p| (p.source, p.url.clone())).collect();
    assert_eq!(urls, [(0, url("000")), (0, url("001")), (1, safe_url)]);
    let counts = source_counts(&sources, &planned);
    assert_eq!(
        counts[0].header_tail(&sources[0]),
        " archives=2 every=1 of=2 modulus=2 sampled=3 too_large=1 other=1 skipped: directory=1 \
         encrypted=0 data_descriptor=0 flags=0 method=0 name=0 empty=0 license: test terms"
    );
    assert_eq!(
        counts[1].header_tail(&sources[1]),
        " archives=1 every=1 of=1 modulus=3 sampled=1 too_large=0 other=1 skipped: directory=0 \
         encrypted=0 data_descriptor=0 flags=0 method=0 name=0 empty=0 license: other terms"
    );
    // The rows go to their own set's group, with that set's header line.
    let (groups, _) = fresh(&s, &sources, None, 4).unwrap();
    let heads: Vec<_> = groups.iter().map(|g| g.head.as_str()).collect();
    assert_eq!(
        heads,
        [
            format!("source gov {BASE}"),
            format!("source safe {safe_base}")
        ]
    );
    let blobs: Vec<Vec<&str>> = groups
        .iter()
        .map(|g| g.rows.iter().map(|r| r.url.as_str()).collect())
        .collect();
    assert_eq!(blobs[0].len(), 3, "{blobs:?}");
    assert_eq!(
        blobs[1],
        [format!(
            "{safe_base}0000-0999/0000.zip#zip=0000003.pdf;data=41;csize=14;method=0"
        )]
    );
    assert_eq!(groups[1].tail, counts[1].header_tail(&sources[1]));
}

#[test]
fn a_directory_read_of_another_length_is_refused() {
    // One extra leading byte that still ends with the tail would move the directory by one.
    let a = archive(&[stored("000/000002.pdf", b"%PDF-1.4 two")], 65_535);
    let mut longer = vec![b'X'];
    longer.extend_from_slice(&a[56..]);
    let to_end = sub(a.len(), 56);
    let mut s = Served::default();
    s.files.insert(url("000"), a);
    s.answers.insert(56, longer);
    let e = plan_sample(&s, &[source(1)], None, 1)
        .unwrap_err()
        .to_string();
    let want = format!(
        "build: {}: directory read is {} bytes, expected {to_end}",
        url("000"),
        add(to_end, 1)
    );
    assert_eq!(e, want);
}

#[test]
fn par_map_runs_at_most_32_workers() {
    // Each item waits (up to 2 s) until `jobs` items are running at once, and the most seen
    // is recorded: 32 jobs reach 32 at once; 40 asked for still run at most 32.
    for jobs in [32, 40] {
        let items: Vec<usize> = (0..jobs).collect();
        let (active, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        par_map(&items, jobs, |_| {
            let now = active.fetch_add(1, Ordering::SeqCst).saturating_add(1);
            most.fetch_max(now, Ordering::SeqCst);
            let start = std::time::Instant::now();
            while active.load(Ordering::SeqCst) < jobs
                && start.elapsed() < std::time::Duration::from_secs(2)
            {
                most.fetch_max(active.load(Ordering::SeqCst), Ordering::SeqCst);
                std::thread::yield_now();
            }
            most.fetch_max(active.load(Ordering::SeqCst), Ordering::SeqCst);
            active.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap();
        assert_eq!(most.load(Ordering::SeqCst), fetch::MAX_JOBS, "{jobs} jobs");
    }
}

#[test]
fn samples_reads_and_hashes_the_members() {
    let s = two_archives();
    let (groups, pins) = fresh(&s, &[source(2)], None, 3).unwrap();
    let [g] = &groups[..] else {
        panic!("one group")
    };
    assert_eq!(g.head, format!("source gov {BASE}"));
    let two = git_blob_id(b"%PDF-1.4 two");
    let four = git_blob_id(b"%PDF-1.7 four, deflated");
    let row = |blob: &str, size, archive: &str, frag: &str| Row {
        blob: blob.to_string(),
        size,
        url: format!("{}#zip={frag}", url(archive)),
    };
    assert_eq!(
        g.rows,
        [
            row(&two, 12, "000", "000/000002.pdf;data=44;csize=12;method=0"),
            row(
                &four,
                23,
                "000",
                "000/000004.PDF;data=169;csize=28;method=8"
            ),
            row(&two, 12, "001", "001/000010.pdf;data=44;csize=12;method=0"),
        ]
    );
    assert_eq!(
        g.tail,
        " archives=2 every=1 of=2 modulus=2 sampled=3 too_large=1 other=1 skipped: directory=1 \
         encrypted=0 data_descriptor=0 flags=0 method=0 name=0 empty=0 license: test terms"
    );
    let (l0, l1) = (s.len(&url("000")), s.len(&url("001")));
    let lengths: Vec<_> = pins.iter().map(|p| (p.url.clone(), p.length)).collect();
    assert_eq!(lengths, [(url("000"), l0), (url("001"), l1)]);
    // Per archive: its length, its whole tail (both archives are short), then per sampled
    // member its 44-byte local header and its data; nothing for the odd, the other and the
    // too-large members. The publish check then reads each local header once more (ADR 0050
    // point 6).
    let mut want = vec![
        (url("000"), 0, 44),
        (url("000"), 125, 44),
        (url("001"), 0, 44),
        (url("000"), 0, 0),
        (url("000"), 0, l0),
        (url("000"), 0, 44),
        (url("000"), 44, 12),
        (url("000"), 125, 44),
        (url("000"), 169, 28),
        (url("001"), 0, 0),
        (url("001"), 0, l1),
        (url("001"), 0, 44),
        (url("001"), 44, 12),
    ];
    want.sort();
    assert_eq!(s.log(), want);
    // The pin is the blob id of the bytes from the central directory (the six entries) to
    // the end (the 22-byte end record); a second run against the pins gives the same groups.
    let a0 = &s.files[&url("000")];
    let names = 14 + 14 + 14 + 15 + 4 + 14;
    let end = &a0[sub(a0.len(), add(22, add(6 * 46, names)))..];
    assert_eq!(&end[..4], b"PK\x01\x02");
    assert_eq!(pins[0].end_blob, git_blob_id(end));
    assert_eq!(fresh(&s, &[source(2)], Some(&pins), 1).unwrap().0, groups);
    // The merge drops the repeated file and counts the rows it kept.
    let m = crate::build::merge("regress", &groups).unwrap();
    assert_eq!(m.entries.len(), 2);
    let line = format!("source gov {BASE} files=2 archives=2 ");
    assert!(m.comments[2].starts_with(&line), "{:?}", m.comments);
}

#[test]
fn crc32_matches_known_values() {
    // The check value of CRC-32/ISO-HDLC, and a member of the Python-written zip of
    // zip_tests.rs (`a/one.pdf`, CRC-32 0x9bafa321 by Python's zipfile).
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b"%PDF-1.0 stored\n"), 0x9BAF_A321);
    assert_eq!(crc32(b""), 0);
}

#[test]
fn a_member_changed_behind_its_pins_fails_the_crc_check() {
    // Same length, same central directory and local header: only member bytes differ, a
    // stored member and a deflated one (inside its stored block, so it still inflates).
    for (m, at) in [
        (stored("000/000002.pdf", b"%PDF-1.4 two"), 44),
        (deflated("000/000002.pdf", b"%PDF-1.4 two"), 49),
    ] {
        let mut a = archive(&[m], 0);
        let mut s = Served::default();
        s.files.insert(url("000"), a.clone());
        let (_, pins) = fresh(&s, &[source(1)], None, 1).unwrap();
        a[at] = b'#';
        s.files.insert(url("000"), a);
        let e = fresh(&s, &[source(1)], Some(&pins), 1)
            .unwrap_err()
            .to_string();
        let want = format!("{}: 000/000002.pdf: CRC-32 is ", url("000"));
        assert!(e.contains(&want), "{e}");
    }
}

#[test]
fn a_range_answered_from_another_offset_fails_the_crc_check() {
    // Two stored members of the same length: the host answers the first data read with the
    // second member's bytes.
    let a = archive(
        &[
            stored("000/000002.pdf", b"%PDF-1.4 two"),
            stored("000/000003.pdf", b"%PDF-1.4 six"),
        ],
        0,
    );
    let mut s = Served::default();
    s.files.insert(url("000"), a);
    s.moved.insert(44, 100);
    let e = fresh(&s, &[source(1)], None, 1).unwrap_err().to_string();
    let want = format!("{}: 000/000002.pdf: CRC-32 is ", url("000"));
    assert!(e.contains(&want), "{e}");
}

#[test]
fn csize_at_its_bound_is_sampled() {
    // 2 data bytes in a non-final stored block, 3 368 548 empty non-final stored blocks, an
    // empty final one: exactly 16 MiB + 64 KiB compressed bytes for a 2-byte file.
    let mut raw = vec![0, 2, 0, 0xFD, 0xFF, b'%', b'P'];
    for _ in 0..3_368_548 {
        raw.extend_from_slice(&[0, 0, 0, 0xFF, 0xFF]);
    }
    raw.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    assert_eq!(w(raw.len()), MAX_MEMBER_CSIZE);
    let mut m = deflated("000/000002.pdf", b"%P");
    m.raw = Some(raw);
    let mut s = Served::default();
    s.files.insert(url("000"), archive(&[m], 0));
    let (groups, _) = fresh(&s, &[source(1)], None, 1).unwrap();
    let rows: Vec<_> = groups[0]
        .rows
        .iter()
        .map(|r| (r.size, r.blob.clone()))
        .collect();
    assert_eq!(rows, [(2, git_blob_id(b"%P"))]);
    assert!(
        s.log().contains(&(url("000"), 44, MAX_MEMBER_CSIZE)),
        "{:?}",
        s.log()
    );
}

#[test]
fn errors_name_the_member() {
    // A deflated member whose only block is not the final one: the stream never ends.
    let mut a = archive(&[deflated("000/000002.pdf", b"%PDF-1.4 two")], 0);
    a[44] = 0;
    let mut s = Served::default();
    s.files.insert(url("000"), a);
    let e = fresh(&s, &[source(1)], None, 1).unwrap_err().to_string();
    let want = format!(
        "{}: 000/000002.pdf: deflate stream is truncated",
        url("000")
    );
    assert!(e.contains(&want), "{e}");
}

/// ADR 0023 item 7 end to end with served archives: shard 2 reads archives 0064 to 0127 but
/// never 0080 (a regress archive), takes every member named the SafeDocs way at modulus 1,
/// and its merge leaves out the blob ids of the prior manifests (regress and earlier shards)
/// and files repeated across archives. Its pins errors name the shard's pins file, and its
/// pins file says its tier.
#[test]
fn a_wide_shard_samples_its_archives_and_skips_prior_blobs() {
    let src = crate::sources::wide_source(2).unwrap();
    let mut s = Served::default();
    for k in 64..128u32 {
        let own = format!("{k:07}.pdf").leak();
        let text = format!("%PDF-1.4 wide {k}");
        let members = [
            stored(own, text.as_bytes()),
            stored("0000001.pdf", b"%PDF-1.4 in every archive"),
            stored("readme.txt", b"other"),
        ];
        s.files.insert(src.archive_url(k), archive(&members, 0));
    }
    let rel = crate::Tier::Wide(2).pins_rel().unwrap();
    let cache = scratch("wide");
    let store = Store::open(&cache, "wide-0002").unwrap();
    let Sampled::Done(groups, pins) = sample_at(&s, &[src], None, &rel, 4, &store, None).unwrap()
    else {
        panic!("no deadline, but partial")
    };
    let [g] = &groups[..] else {
        panic!("one group")
    };
    assert_eq!(g.rows.len(), 63 * 2, "two members of 63 archives");
    let skipped = src.archive_url(80);
    assert!(
        s.log().iter().all(|(u, _, _)| *u != skipped),
        "0080 is regress"
    );
    assert_eq!(pins.len(), 63);
    assert!(g.tail.starts_with(
        " archives=63 every=1 first=64 last=127 except_every=80 of=7933 modulus=1 sampled=126 \
         too_large=0 other=63 "
    ));
    // The merge after a prior manifest holding archive 0064's own file and nothing else.
    let prior_entry = |text: &str| Entry {
        blob: git_blob_id(text.as_bytes()),
        size: 0,
        url: String::new(),
        member: None,
    };
    let prior = crate::manifest::Manifest {
        comments: Vec::new(),
        entries: vec![prior_entry("%PDF-1.4 wide 64")],
    };
    let regress = "tools/corpus/manifests/regress.tsv";
    let m = crate::build::merge_after("wide-0002", &[(regress, &prior)], &groups).unwrap();
    // 62 own files (0064's is in the prior manifest) and the shared file once.
    assert_eq!(m.entries.len(), 63);
    assert!(m.entries.iter().all(|e| e.blob != prior.entries[0].blob));
    assert_eq!(m.comments[2], format!("excludes {regress} rows=1"));
    assert!(
        m.comments[3].contains(" files=63 archives=63 "),
        "{:?}",
        m.comments
    );
    // Two priors, each holding files of the shard: every prior's files are left out, not only
    // the last one's, and each gets its line in order.
    let later = crate::manifest::Manifest {
        comments: Vec::new(),
        entries: vec![
            prior_entry("%PDF-1.4 wide 65"),
            prior_entry("%PDF-1.4 in every archive"),
        ],
    };
    let shard1 = "tools/corpus/manifests/wide/0001.tsv";
    let priors = [(regress, &prior), (shard1, &later)];
    let m = crate::build::merge_after("wide-0002", &priors, &groups).unwrap();
    assert_eq!(
        m.entries.len(),
        61,
        "63 own files less 0064 and 0065, no shared file"
    );
    for e in prior.entries.iter().chain(&later.entries) {
        assert!(m.entries.iter().all(|r| r.blob != e.blob));
    }
    assert_eq!(m.comments[2], format!("excludes {regress} rows=1"));
    assert_eq!(m.comments[3], format!("excludes {shard1} rows=2"));
    assert!(m.comments[4].contains(" files=61 "), "{:?}", m.comments);
    // Its pins: written for the tier, read back, and checked with its path in the errors.
    let text = write_pins_for(&pins, "wide-0002");
    assert!(text.starts_with(
        "# Archive pins of the wide-0002 tier. Written by `jpdf-corpus build wide-0002 --repin`"
    ));
    assert_eq!(parse_pins_at(&text, &rel).unwrap(), pins_of_lines(&pins, 5));
    let mut bad = parse_pins_at(&text, &rel).unwrap();
    bad[1].length = bad[1].length.saturating_add(1);
    let e = plan_sample_at(&s, &[src], Some(&bad), &rel, 2)
        .unwrap_err()
        .to_string();
    assert!(
        e.ends_with("not the pinned length (tools/corpus/manifests/wide/0002-pins.tsv:6)"),
        "{e}"
    );
    let e = parse_pins_at("x\n", &rel).unwrap_err();
    assert!(
        e.starts_with("tools/corpus/manifests/wide/0002-pins.tsv:1: "),
        "{e}"
    );
    assert!(plan_sample_at(&s, &[src], Some(&bad[..62]), &rel, 2).is_err());
}

/// `pins` with their `line` set as a pins file whose first row is line `first` gives them.
fn pins_of_lines(pins: &[Pin], first: usize) -> Vec<Pin> {
    pins.iter()
        .enumerate()
        .map(|(i, p)| Pin {
            line: add(first, i),
            ..p.clone()
        })
        .collect()
}

#[path = "resume_tests.rs"]
mod resumed;
