//! ADR 0050's tests (a) to (f) at the archive sample (specs/tooling/corpus.md item 10, "Tests"):
//! runs stopped by a deadline or a failure and run again, records refused each way, and the
//! lock. The host is the in-memory one of the archive tests; the clock counts the member data
//! reads made so far, so a deadline falls at an exact member.

use std::path::PathBuf;

use super::*;

/// Three archives of `source(3)`: `000.zip` with two sampled members, `001.zip` and `002.zip`
/// with one each. Every member's bytes are 13 or 14 long (no request but a data read has
/// that length).
fn three() -> Served {
    let mut s = Served::default();
    for (n, members) in [
        (
            "000",
            vec![
                stored("000/000002.pdf", b"%PDF-1.4 zero"),
                deflated("000/000004.pdf", b"%PDF-1.4 four"),
            ],
        ),
        ("001", vec![stored("001/000010.pdf", b"%PDF-1.4 ten")]),
        ("002", vec![stored("002/000012.pdf", b"%PDF-1.4 twelve")]),
    ] {
        s.files.insert(url(n), archive(&members, 0));
    }
    s
}

/// The archives whose member data a run read, in request order, each once per data read
/// (no length, tail, directory or local header request: 44 bytes for a GovDocs1 name, 41
/// for a SafeDocs one).
fn bodies(s: &Served) -> Vec<String> {
    s.log
        .lock()
        .unwrap()
        .iter()
        .filter(|(u, _, len)| ![0, 41, 44, s.len(u)].contains(len))
        .map(|(u, _, _)| u.clone())
        .collect()
}

/// [`bodies`], each archive once, sorted.
fn read_archives_of(s: &Served) -> Vec<String> {
    let mut b = bodies(s);
    b.sort();
    b.dedup();
    b
}

/// A cache for `tier` with its paths.
struct Cache {
    dir: PathBuf,
    tier: &'static str,
}

impl Cache {
    fn new(name: &str, tier: &'static str) -> Self {
        Self {
            dir: scratch(name),
            tier,
        }
    }

    fn store(&self) -> Store {
        Store::open(&self.dir, self.tier).unwrap()
    }

    fn record(&self, u: &str) -> PathBuf {
        self.dir
            .join("build")
            .join(self.tier)
            .join(format!("{}.rec", git_blob_id(u.as_bytes())))
    }

    fn kept(&self, blob: &str) -> PathBuf {
        self.dir.join(self.tier).join(format!("{blob}.pdf"))
    }
}

impl Drop for Cache {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// One run on `s` with one job, the clock counting data reads, a deadline `at` that many.
fn run(s: &Served, c: &Cache, pins: Option<&[Pin]>, at: Option<u64>) -> Result<Sampled, Error> {
    let clock = || u64::try_from(bodies(s).len()).unwrap();
    let deadline = at.map(|at| Deadline { at, now: &clock });
    let store = c.store();
    sample(s, &[source(3)], pins, 1, &store, deadline.as_ref())
}

/// [`run`] with no pins or deadline, and the lines it printed through its store.
fn run_said(s: &Served, c: &Cache) -> (Sampled, Vec<String>) {
    let store = c.store();
    let got = sample(s, &[source(3)], None, 1, &store, None).unwrap();
    (got, store.said())
}

/// The lines of `said` that start with `prefix`.
fn lines(said: &[String], prefix: &str) -> Vec<String> {
    said.iter()
        .filter(|l| l.starts_with(prefix))
        .cloned()
        .collect()
}

/// The files one publishing run writes: the rendered manifest and pins.
fn published(got: Sampled) -> (String, String) {
    let Sampled::Done(groups, pins) = got else {
        panic!("partial")
    };
    let m = crate::build::merge("regress", &groups).unwrap();
    (crate::build::render(&m).unwrap(), write_pins(&pins))
}

fn clear(s: &Served) {
    s.log.lock().unwrap().clear();
}

/// The files one uninterrupted run on a fresh cache writes.
fn one_run(s: &Served) -> (String, String) {
    let c = Cache::new("one-run", "regress");
    let got = published(run(s, &c, None, None).unwrap());
    clear(s);
    got
}

fn partial(got: Result<Sampled, Error>) -> (usize, usize) {
    match got.unwrap() {
        Sampled::Partial { done, planned } => (done, planned),
        Sampled::Done(..) => panic!("done"),
    }
}

/// (a) Stopped at each archive boundary (before archive 0, 1 and 2: after 0, 2 and 3 data
/// reads), then run again to the end: the output is one run's, and the second run reads
/// exactly the archives the first left. A full run's kept files are the tier's fetch cache.
#[test]
fn a_run_stopped_at_each_archive_boundary_resumes_to_one_runs_output() {
    let s = three();
    let want = one_run(&s);
    for (at, done, rest) in [
        (0, 0, &["000", "001", "002"][..]),
        (2, 1, &["001", "002"]),
        (3, 2, &["002"]),
    ] {
        let c = Cache::new("boundary", "regress");
        assert_eq!(partial(run(&s, &c, None, Some(at))), (done, 3), "at {at}");
        clear(&s);
        assert_eq!(published(run(&s, &c, None, None).unwrap()), want, "at {at}");
        let rest: Vec<String> = rest.iter().map(|n| url(n)).collect();
        assert_eq!(read_archives_of(&s), rest, "at {at}");
        clear(&s);
    }
    // The kept files: `fetch` on the same cache finds every archive row and downloads none.
    let c = Cache::new("kept", "regress");
    let (text, _) = published(run(&s, &c, None, None).unwrap());
    let m = crate::manifest::parse("m", text.as_bytes()).unwrap();
    let opts = fetch::Options {
        curl: PathBuf::from("/nonexistent/curl"),
        ..fetch::Options::default()
    };
    let r = fetch::fetch(&m.entries, &c.dir.join("regress"), &opts);
    assert_eq!((r.cached, r.downloaded, r.total), (4, 0, 4), "{r:?}");
}

/// (a) for a `wide`-like set (a SafeDocs layout that skips archives, `merge_after` an earlier
/// manifest): stopped after its first archive and run again, the shard's files are one run's.
#[test]
fn a_wide_like_set_resumes_to_one_runs_output() {
    let base = "https://digitalcorpora.s3.amazonaws.com/corpora/files/safe/zipfiles/";
    let src = ArchiveSource {
        name: "safe",
        base,
        layout: Layout::SafeDocs,
        archives: 5,
        first: 1,
        end: 5,
        every: 1,
        except_every: 2,
        modulus: 1,
        license: "terms",
    };
    let mut s = Served::default();
    for k in [1u32, 3] {
        let own = format!("{k:07}.pdf").leak();
        let members = [
            stored(own, format!("%PDF wide {k}").as_bytes()),
            stored("0000009.pdf", b"%PDF-1 prior"),
        ];
        s.files.insert(src.archive_url(k), archive(&members, 0));
    }
    let prior = crate::manifest::Manifest {
        comments: Vec::new(),
        entries: vec![Entry {
            blob: git_blob_id(b"%PDF-1 prior"),
            size: 12,
            url: "https://raw.githubusercontent.com/o/r/c/p.pdf".into(),
            member: None,
        }],
    };
    let rel = crate::Tier::Wide(1).pins_rel().unwrap();
    let go = |c: &Cache, at: Option<u64>| {
        let clock = || u64::try_from(bodies(&s).len()).unwrap();
        let deadline = at.map(|at| Deadline { at, now: &clock });
        sample_at(&s, &[src], None, &rel, 1, &c.store(), deadline.as_ref()).unwrap()
    };
    let text = |got: Sampled| {
        let Sampled::Done(groups, pins) = got else {
            panic!("partial")
        };
        let m = crate::build::merge_after("wide-0001", &[("regress.tsv", &prior)], &groups);
        (
            crate::build::render(&m.unwrap()).unwrap(),
            write_pins_for(&pins, "wide-0001"),
        )
    };
    let one = Cache::new("wide-one", "wide-0001");
    let want = text(go(&one, None));
    assert!(want.0.contains("excludes regress.tsv rows=1"), "{}", want.0);
    clear(&s);
    let c = Cache::new("wide-two", "wide-0001");
    // Two members of the first archive are read before the second archive's gate.
    let Sampled::Partial { done, planned } = go(&c, Some(2)) else {
        panic!("done")
    };
    assert_eq!((done, planned), (1, 2));
    clear(&s);
    assert_eq!(text(go(&c, None)), want);
    assert_eq!(read_archives_of(&s), [src.archive_url(3)]);
}

/// (b) A deadline mid-archive: the started archive finishes, only finished archives have
/// records. An archive whose first member is claimed one data read before the deadline starts;
/// one claimed at it does not.
#[test]
fn a_deadline_finishes_started_archives_and_starts_none_at_it() {
    let s = three();
    // At 1: archive 0 starts at 0 and finishes its second member after the deadline; archive 1
    // is claimed at 2.
    let c = Cache::new("mid", "regress");
    assert_eq!(partial(run(&s, &c, None, Some(1))), (1, 3));
    assert_eq!(read_archives_of(&s), [url("000")]);
    let has = |n: &str| c.record(&url(n)).is_file();
    assert_eq!([has("000"), has("001"), has("002")], [true, false, false]);
    clear(&s);
    // Archive 1's first member is claimed after 2 data reads: at 3 it starts (one before), at
    // 2 it does not (at the deadline).
    for (at, done, records) in [(3, 2, [true, true, false]), (2, 1, [true, false, false])] {
        let c = Cache::new("edge", "regress");
        assert_eq!(partial(run(&s, &c, None, Some(at))), (done, 3), "at {at}");
        let has = |n: &str| c.record(&url(n)).is_file();
        assert_eq!([has("000"), has("001"), has("002")], records, "at {at}");
        clear(&s);
    }
}

/// A host that fails every read of `url` at `start` (a member that failed its attempts).
struct Failing<'a> {
    inner: &'a Served,
    url: String,
    start: u64,
}

impl Ranges for Failing<'_> {
    fn length(&self, url: &str) -> Result<u64, String> {
        self.inner.length(url)
    }

    fn read(&self, url: &str, start: u64, len: u64) -> Result<Vec<u8>, String> {
        if url == self.url && start == self.start {
            self.inner.log.lock().unwrap().push((url.into(), start, 0));
            return Err("HTTP 503 after 3 attempts".into());
        }
        self.inner.read(url, start, len)
    }
}

/// (d) A member that fails in the third archive: the run fails with that error, the first two
/// archives' records stay, and the next run reads only the third.
#[test]
fn a_failure_keeps_the_finished_archives() {
    let s = three();
    let want = one_run(&s);
    let c = Cache::new("fail", "regress");
    let host = Failing {
        inner: &s,
        url: url("002"),
        start: 44,
    };
    let store = c.store();
    let e = sample(&host, &[source(3)], None, 1, &store, None)
        .unwrap_err()
        .to_string();
    let all = ["000", "001", "002"].map(|n| format!("archive read: {}", url(n)));
    assert_eq!(lines(&store.said(), "archive read: "), all);
    drop(store);
    assert!(
        e.ends_with("002.zip: 002/000012.pdf: HTTP 503 after 3 attempts"),
        "{e}"
    );
    let has = |n: &str| c.record(&url(n)).is_file();
    assert_eq!([has("000"), has("001"), has("002")], [true, true, false]);
    clear(&s);
    let (got, said) = run_said(&s, &c);
    assert_eq!(published(got), want);
    assert_eq!(
        lines(&said, "archive read: "),
        [format!("archive read: {}", url("002"))]
    );
    assert_eq!(lines(&said, "record not used: "), Vec::<String>::new());
    assert_eq!(read_archives_of(&s), [url("002")]);
}

/// (e) `--repin`, the host changing archive 1 between runs: the second run reads only that
/// archive, and its pins are the host's new ones (one run's on the changed host).
#[test]
fn repin_reads_again_only_the_archive_the_host_changed() {
    let mut s = three();
    let c = Cache::new("repin", "regress");
    let first = published(run(&s, &c, None, None).unwrap());
    s.files.insert(
        url("001"),
        archive(&[stored("001/000010.pdf", b"%PDF-1.4 TEN!")], 0),
    );
    let want = one_run(&s);
    assert_ne!(want.1, first.1, "the pin changed");
    clear(&s);
    assert_eq!(published(run(&s, &c, None, None).unwrap()), want);
    assert_eq!(read_archives_of(&s), [url("001")]);
}

/// Changes the cache of archive 001 (one member, `ten`) the way `case` names.
fn spoil(case: &str, c: &Cache) {
    let rec = c.record(&url("001"));
    let ten = c.kept(&git_blob_id(b"%PDF-1.4 ten"));
    let text = std::fs::read_to_string(&rec).unwrap();
    let last = text.lines().last().unwrap().to_string();
    let edit = |new: String| {
        assert_ne!(new, text, "{case}: the case changed nothing");
        std::fs::write(&rec, new).unwrap();
    };
    let gone = || std::fs::remove_file(&rec).unwrap();
    match case {
        "parse" => edit(text.replacen("jpdf-corpus", "jpdf-carpus", 1)),
        "newline" => edit(text.trim_end().to_string()),
        "upper" => edit(text.replace(&last, &last.replace(['a', 'b', 'c'], "A"))),
        "pin" => edit(text.replacen('\t', "\t1", 1)),
        "more" => edit(format!("{text}{last}\n")),
        "less" => edit(text.replace(&format!("{last}\n"), "")),
        "header" => edit(text.replace("pdf\t0\t", "pdf\t1\t")),
        "url" => drop(std::fs::copy(c.record(&url("002")), &rec).unwrap()),
        "link" => {
            let copy = c.dir.join("good-copy");
            std::fs::rename(&rec, &copy).unwrap();
            std::os::unix::fs::symlink(&copy, &rec).unwrap();
        }
        "fifo" => {
            gone();
            let ok = std::process::Command::new("mkfifo").arg(&rec).status();
            assert!(ok.unwrap().success());
        }
        "dir" => {
            gone();
            std::fs::create_dir_all(rec.join("inside")).unwrap();
        }
        "missing" => std::fs::remove_file(&ten).unwrap(),
        "size" => std::fs::write(&ten, b"%PDF-1.4 ten.").unwrap(),
        "blob" => std::fs::write(&ten, b"%PDF-1.4 TEN").unwrap(),
        // Other bytes of the same size under the blob id the record carries: only the CRC-32
        // check catches them.
        "crc" => {
            let other = b"%PDF-1.4 TEN";
            std::fs::write(c.kept(&git_blob_id(other)), other).unwrap();
            edit(text.replace(&git_blob_id(b"%PDF-1.4 ten"), &git_blob_id(other)));
        }
        _ => panic!("no case {case}"),
    }
}

/// (c) Each way a record is not used makes its archive be read again (and only it), and the
/// output stays one run's: a bad first line, no final newline, an uppercase blob id, another
/// pin, another URL (another archive's record), one member more, one less, another header
/// offset, a symbolic link to a good copy, a FIFO, a directory, a kept file missing, of
/// another size, of another blob id, and other bytes under the record's blob id. Each case
/// starts from a full run's records and kept files; one left as it was is used.
#[test]
fn a_record_not_used_is_read_again() {
    let s = three();
    let want = one_run(&s);
    // Each case and the start of the reason the run prints for it (`_` for a space).
    let cases = "parse:bad_first_line newline:does_not_end upper:line_3:_bad_blob_id \
                 pin:its_pin_differs more:its_members_differ less:its_members_differ \
                 header:its_members_differ url:its_URL_differs link:opening_it: \
                 fifo:not_a_regular_file dir:not_a_regular_file missing:kept_file_ \
                 size:kept_file_ blob:kept_file_ crc:kept_file_";
    let u = url("001");
    for (case, why) in cases.split_whitespace().filter_map(|c| c.split_once(':')) {
        let c = Cache::new("unused", "regress");
        assert_eq!(published(run(&s, &c, None, None).unwrap()), want, "{case}");
        spoil(case, &c);
        clear(&s);
        let (got, said) = run_said(&s, &c);
        assert_eq!(published(got), want, "{case}");
        let unused = lines(&said, "record not used: ");
        let start = format!("record not used: {u}: {}", why.replace('_', " "));
        assert!(
            unused.len() == 1 && unused[0].starts_with(&start),
            "{case}: {said:?}"
        );
        let end = match case {
            "size" => " bytes",
            "blob" => "another blob id",
            "crc" => "CRC-32 differs from the central directory's",
            _ => "",
        };
        assert!(unused[0].ends_with(end), "{case}: {said:?}");
        assert_eq!(
            lines(&said, "archive read: "),
            [format!("archive read: {u}")]
        );
        assert_eq!(read_archives_of(&s), [url("001")], "{case}");
        assert!(c.record(&url("001")).is_file(), "{case}: a new record");
        clear(&s);
    }
    let c = Cache::new("used", "regress");
    published(run(&s, &c, None, None).unwrap());
    clear(&s);
    assert_eq!(published(run(&s, &c, None, None).unwrap()), want);
    assert_eq!(read_archives_of(&s), Vec::<String>::new());
    clear(&s);
}

/// (c) The 32 MiB cap: a record one byte over it is refused for its size, one at it is read
/// (and then refused by the parser, since no record of `source(3)` is that long). Through
/// `load`, which gives the reason a run prints.
#[test]
fn a_record_over_the_cap_is_refused_and_one_at_it_is_read() {
    let s = three();
    let c = Cache::new("cap", "regress");
    published(run(&s, &c, None, None).unwrap());
    let store = c.store();
    let planned = plan_sample(&s, &[source(3)], None, 1).unwrap();
    let p = &planned[1];
    let path = c.record(&p.url);
    let cap = usize::try_from(resume::MAX_RECORD_BYTES).unwrap();
    // `cap` bytes ending with a newline: read whole, refused by its first line.
    let lines = |len: usize| [vec![b'a'; sub(len, 1)], vec![b'\n']].concat();
    std::fs::write(&path, lines(cap)).unwrap();
    let e = store.load(p).unwrap_err();
    assert_eq!(e, "bad first line", "at the cap");
    std::fs::write(&path, lines(add(cap, 1))).unwrap();
    let e = store.load(p).unwrap_err();
    assert_eq!(e, format!("more than {cap} bytes"), "one over");
}

/// (c) A local header whose extra field the host changed between runs, with the same central
/// directory (so the same pin): the publishing run reads that archive again and publishes
/// the new offset with bytes read at it, one run's output on the changed host.
#[test]
fn a_local_header_changed_on_the_host_sends_its_archive_back() {
    // 001.zip with 4 bytes between its member's data and the directory; then the same
    // archive with those 4 bytes moved into the local header's extra field.
    let mut s = three();
    let plain = archive(&[stored("001/000010.pdf", b"%PDF-1.4 ten")], 0);
    let data = 44;
    let cd = add(data, 12);
    let mut gap = plain[..cd].to_vec();
    gap.extend_from_slice(b"XXXX");
    gap.extend_from_slice(&plain[cd..]);
    let eocd = sub(gap.len(), 22);
    let at = add(eocd, 16);
    gap[at..add(at, 4)].copy_from_slice(&u32::try_from(add(cd, 4)).unwrap().to_le_bytes());
    let mut extra = gap[..data].to_vec();
    extra[28] = 4;
    extra.extend_from_slice(b"XXXX");
    extra.extend_from_slice(&gap[data..cd]);
    extra.extend_from_slice(&gap[add(cd, 4)..]);
    assert_eq!(extra.len(), gap.len());
    assert_eq!(
        &extra[add(cd, 4)..],
        &gap[add(cd, 4)..],
        "same directory and end"
    );
    s.files.insert(url("001"), gap);
    let c = Cache::new("extra", "regress");
    let before = published(run(&s, &c, None, None).unwrap());
    assert!(before.0.contains("001/000010.pdf;data=44;"), "{}", before.0);
    s.files.insert(url("001"), extra);
    let want = one_run(&s);
    assert!(want.0.contains("001/000010.pdf;data=48;"), "{}", want.0);
    assert_eq!(want.1, before.1, "same pins");
    clear(&s);
    assert_eq!(published(run(&s, &c, None, None).unwrap()), want);
    assert_eq!(read_archives_of(&s), [url("001")]);
}

/// (f) The lock: a second store of the same tier is refused while the first lives (and
/// taken once it is dropped; another tier is free). A link, a FIFO or a directory at the
/// lock's name is a usage error, at once. A staged record a killed run left is removed.
#[test]
fn one_run_per_tier_and_staged_records_are_removed() {
    let c = Cache::new("lock", "regress");
    let first = c.store();
    let e = Store::open(&c.dir, "regress").unwrap_err();
    assert!(matches!(e, Error::Usage(_)), "{e:?}");
    assert!(
        e.to_string()
            .contains("another build of regress holds the lock"),
        "{e}"
    );
    let other = Store::open(&c.dir, "wide-0001").unwrap();
    drop((first, other));
    drop(c.store());
    let lock = c.dir.join("build/regress/lock");
    let elsewhere = c.dir.join("elsewhere");
    std::fs::write(&elsewhere, b"").unwrap();
    for (name, make) in [
        (
            "a link",
            Box::new(|| std::os::unix::fs::symlink(&elsewhere, &lock).unwrap()) as Box<dyn Fn()>,
        ),
        (
            "a dangling link",
            Box::new(|| std::os::unix::fs::symlink(c.dir.join("none"), &lock).unwrap()),
        ),
        (
            "a FIFO",
            Box::new(|| {
                assert!(
                    std::process::Command::new("mkfifo")
                        .arg(&lock)
                        .status()
                        .unwrap()
                        .success()
                )
            }),
        ),
        (
            "a directory",
            Box::new(|| std::fs::create_dir(&lock).unwrap()),
        ),
    ] {
        let _ = std::fs::remove_file(&lock);
        make();
        let e = Store::open(&c.dir, "regress").unwrap_err();
        assert!(matches!(e, Error::Usage(_)), "{name}: {e:?}");
        assert!(e.to_string().contains("not a regular file"), "{name}: {e}");
        if lock.is_dir() && !lock.is_symlink() {
            std::fs::remove_dir(&lock).unwrap();
        }
    }
    // A staged record (its name ends `.tmp`) is removed; a record and other names stay.
    let dir = c.dir.join("build/regress");
    for n in ["a.rec.123.0.tmp", "x.rec", "x.tmpl"] {
        std::fs::write(dir.join(n), b"x").unwrap();
    }
    drop(c.store());
    let mut left: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["lock", "x.rec", "x.tmpl"]);
}
