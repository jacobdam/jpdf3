//! Fetch behavior with a curl stand-in, and the committed manifests
//! (specs/tooling/corpus.md, "Tests").
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jpdf_corpus::fetch::{Options, Report, fetch, select};
use jpdf_corpus::manifest::{self, Entry, Member, Method};
use jpdf_corpus::sha1::git_blob_id;
use jpdf_corpus::{Error, Tier, archive, repo_root, sources};

#[cfg(test)]
fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("corpus-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("serve")).unwrap();
    std::fs::create_dir_all(d.join("out")).unwrap();
    d
}

/// A curl stand-in: writes `<dir>/serve/<last URL segment>` to stdout (only the bytes of
/// `--range` when given), logs each argv line to `<dir>/log`. Names starting with `fail` exit
/// 22, `big` exit 63, `flaky` fail once, `flood` write without end (an old curl that ignores
/// `--max-filesize` without a Content-Length), and `whole` ignore `--range` (a server that
/// answers 200 with the whole archive).
#[cfg(test)]
fn fake_curl(dir: &Path) -> PathBuf {
    let script = format!(
        r#"#!/bin/sh
echo "$*" >> '{d}/log'
url=
range=
while [ $# -gt 0 ]; do
  case "$1" in --url) url=$2; shift;; --range) range=$2; shift;; esac
  shift
done
name=${{url##*/}}
case "$name" in
  fail*) echo "could not resolve" >&2; exit 22;;
  big*) exit 63;;
  flaky*) if [ ! -f '{d}/flaked' ]; then touch '{d}/flaked'; exit 7; fi;;
  flood*) exec yes;;
  whole*) range=;;
esac
[ -f '{d}/serve/'"$name" ] || exit 22
if [ -n "$range" ]; then
  first=${{range%-*}}; last=${{range#*-}}
  tail -c +$((first + 1)) '{d}/serve/'"$name" | head -c $((last - first + 1))
  exit 0
fi
cat '{d}/serve/'"$name"
"#,
        d = dir.display()
    );
    let p = dir.join("curl");
    std::fs::write(&p, script).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

#[cfg(test)]
fn entry(name: &str, bytes: &[u8]) -> Entry {
    Entry {
        blob: git_blob_id(bytes),
        size: bytes.len() as u64,
        url: format!("https://raw.githubusercontent.com/o/r/c/{name}"),
        member: None,
    }
}

#[cfg(test)]
fn opts(curl: PathBuf) -> Options {
    Options {
        curl,
        jobs: 3,
        retry_delay: Duration::ZERO,
    }
}

#[test]
fn downloads_verifies_and_reuses() {
    let d = scratch("ok");
    let curl = fake_curl(&d);
    let files: [(&str, &[u8]); 3] = [
        ("a.pdf", b"%PDF-1.7 a"),
        ("b c.pdf", b"bb"),
        ("flaky.pdf", b"f"),
    ];
    let mut entries = Vec::new();
    for (name, bytes) in files {
        std::fs::write(d.join("serve").join(name.replace(' ', "%20")), bytes).unwrap();
        entries.push(entry(name, bytes));
    }
    let out = d.join("out");
    let r = fetch(&entries, &out, &opts(curl.clone()));
    assert_eq!((r.total, r.cached, r.downloaded), (3, 0, 3), "{r:?}");
    assert!(r.failed.is_empty() && r.integrity.is_empty(), "{r:?}");
    for e in &entries {
        let bytes = std::fs::read(out.join(format!("{}.pdf", e.blob))).unwrap();
        assert_eq!(git_blob_id(&bytes), e.blob);
    }
    let log = std::fs::read_to_string(d.join("log")).unwrap();
    assert_eq!(
        log.lines().count(),
        4,
        "flaky.pdf took two attempts:\n{log}"
    );
    for line in log.lines() {
        assert!(
            line.starts_with("-q --proto =https --proto-redir =https "),
            "{line}"
        );
        assert!(line.contains("--max-filesize "), "{line}");
        // Redirects fail instead of reaching an unchecked host; the body goes to stdout.
        assert!(line.contains(" --max-redirs 0 "), "{line}");
        assert!(line.contains(" --location --path-as-is "), "{line}");
        assert!(!line.contains("--output"), "{line}");
    }
    assert!(
        log.contains("--url https://raw.githubusercontent.com/o/r/c/b%20c.pdf"),
        "{log}"
    );
    assert_eq!(r.summary(), "fetched 3/3 (0 cached, 0 failed, 0 integrity)");

    // Second run: everything verified from disk, curl never called.
    std::fs::remove_file(d.join("log")).unwrap();
    let r = fetch(&entries, &out, &opts(curl.clone()));
    assert_eq!((r.cached, r.downloaded), (3, 0), "{r:?}");
    assert!(!d.join("log").exists());

    // A corrupted cached file is downloaded again.
    std::fs::write(out.join(format!("{}.pdf", entries[0].blob)), b"%PDF-1.7 X").unwrap();
    let r = fetch(&entries, &out, &opts(curl));
    assert_eq!((r.cached, r.downloaded), (2, 1), "{r:?}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn wrong_bytes_are_integrity_failures() {
    let d = scratch("integrity");
    let curl = fake_curl(&d);
    // Served bytes differ from the manifest: same size, wrong hash; and wrong size.
    std::fs::write(d.join("serve/hash.pdf"), b"XX").unwrap();
    std::fs::write(d.join("serve/size.pdf"), b"XXX").unwrap();
    std::fs::write(d.join("serve/short.pdf"), b"X").unwrap();
    let entries = [
        entry("hash.pdf", b"YY"),
        entry("size.pdf", b"ZZ"),
        entry("big.pdf", b"WW"),
        entry("short.pdf", b"VV"),
    ];
    let out = d.join("out");
    let r = fetch(&entries, &out, &opts(curl));
    assert_eq!(r.integrity.len(), 4, "{r:?}");
    assert!(
        r.integrity
            .iter()
            .any(|m| m.contains("short.pdf: size is 1, expected 2")),
        "{r:?}"
    );
    assert!(
        r.integrity
            .iter()
            .any(|m| m.contains("hash.pdf: blob id is")),
        "{r:?}"
    );
    assert!(
        r.integrity
            .iter()
            .any(|m| m.contains("size.pdf: size is more than 2, expected 2")),
        "{r:?}"
    );
    assert!(
        r.integrity
            .iter()
            .any(|m| m.contains("big.pdf: curl exit Some(63)")),
        "{r:?}"
    );
    // No retries on integrity failures, and nothing is left behind.
    let log = std::fs::read_to_string(d.join("log")).unwrap();
    assert_eq!(log.lines().count(), 4, "{log}");
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
    std::fs::remove_dir_all(&d).unwrap();
}

/// A body without end is cut at the manifest size + 1 byte: an integrity failure, no hang,
/// nothing left behind (curl < 8.4 doesn't enforce `--max-filesize` without Content-Length).
#[test]
fn an_endless_body_is_cut_at_the_size() {
    let d = scratch("flood");
    let curl = fake_curl(&d);
    let entries = [entry("flood.pdf", b"%PDF-1.7 short")];
    let out = d.join("out");
    let start = std::time::Instant::now();
    let r = fetch(&entries, &out, &opts(curl));
    assert!(
        start.elapsed() < Duration::from_secs(30),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(r.integrity.len(), 1, "{r:?}");
    assert!(
        r.integrity[0]
            .contains("flood.pdf: size is more than 14, expected 14 (stopped after 15 bytes)"),
        "{r:?}"
    );
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
    std::fs::remove_dir_all(&d).unwrap();
}

/// A FIFO (or any non-file) in place of a cached `<blob>.pdf` is not opened (that would
/// block forever); the file is downloaded again and replaces it.
#[test]
fn a_fifo_in_the_cache_is_replaced_not_read() {
    let d = scratch("fifo");
    let curl = fake_curl(&d);
    let bytes = b"%PDF-1.7 fifo";
    std::fs::write(d.join("serve/f.pdf"), bytes).unwrap();
    let entries = vec![entry("f.pdf", bytes)];
    let out = d.join("out");
    let dst = out.join(format!("{}.pdf", entries[0].blob));
    let st = std::process::Command::new("mkfifo")
        .arg(&dst)
        .status()
        .unwrap();
    assert!(st.success());
    let (tx, rx) = std::sync::mpsc::channel();
    let (e2, o2) = (entries.clone(), out.clone());
    std::thread::spawn(move || {
        let _ = tx.send(fetch(&e2, &o2, &opts(curl)));
    });
    let r = rx
        .recv_timeout(Duration::from_secs(30))
        .expect("fetch blocked on the FIFO");
    assert_eq!((r.cached, r.downloaded), (0, 1), "{r:?}");
    assert!(std::fs::metadata(&dst).unwrap().is_file());
    assert_eq!(std::fs::read(&dst).unwrap(), bytes);
    std::fs::remove_dir_all(&d).unwrap();
}

/// `Tier::load` refuses a FIFO or a directory at the manifest from the opened handle, and a
/// FIFO with no writer doesn't block the open (specs/tooling/fsio.md, ADR 0044). The root is
/// canonical: the read refuses a checkout reached through a link.
#[test]
fn manifest_load_refuses_non_regular_files() {
    let rel = Tier::Regress.manifest_rel();
    let make = |name: &str| {
        let root = scratch(name).canonicalize().unwrap();
        std::fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
        root
    };
    let dir_root = make("manifest-dir");
    std::fs::create_dir(dir_root.join(rel)).unwrap();
    let fifo_root = make("manifest-fifo");
    let st = std::process::Command::new("mkfifo")
        .arg(fifo_root.join(rel))
        .status()
        .unwrap();
    assert!(st.success());
    for root in [dir_root, fifo_root] {
        let (tx, rx) = std::sync::mpsc::channel();
        let r2 = root.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Tier::Regress.load(&r2).map_err(|e| e.to_string()));
        });
        let r = rx
            .recv_timeout(Duration::from_secs(30))
            .expect("the manifest read blocked");
        let e = r.unwrap_err();
        assert!(e.contains("not a regular file"), "{e}");
        assert!(e.contains(&root.join(rel).display().to_string()), "{e}");
        std::fs::remove_dir_all(&root).unwrap();
    }
}

/// The manifest cap is inclusive: a manifest of `MAX_MANIFEST_BYTES` parses, one byte more is
/// refused before parsing.
#[test]
fn manifest_size_cap() {
    let rel = Tier::Regress.manifest_rel();
    let root = scratch("manifest-cap").canonicalize().unwrap();
    std::fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
    let cap = usize::try_from(manifest::MAX_MANIFEST_BYTES).unwrap();
    std::fs::write(root.join(rel), vec![b'#'; cap]).unwrap();
    assert_eq!(Tier::Regress.load(&root).unwrap().comments.len(), 1);
    std::fs::write(root.join(rel), vec![b'#'; cap + 1]).unwrap();
    match Tier::Regress.load(&root) {
        Err(Error::Repo(e)) => assert!(
            matches!(e.kind, jpdf_fsio::ReadErrorKind::TooLarge(n) if n == manifest::MAX_MANIFEST_BYTES),
            "{e}"
        ),
        other => panic!("{other:?}"),
    }
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn download_failures_and_the_infra_threshold() {
    let d = scratch("fail");
    let curl = fake_curl(&d);
    let mut entries = Vec::new();
    for i in 0..198 {
        let name = format!("f{i}.pdf");
        let bytes = name.as_bytes().to_vec();
        std::fs::write(d.join("serve").join(&name), &bytes).unwrap();
        entries.push(entry(&name, &bytes));
    }
    entries.push(entry("fail1.pdf", b"1"));
    entries.push(entry("fail2.pdf", b"2"));
    let r = fetch(&entries, &d.join("out"), &opts(curl.clone()));
    assert_eq!((r.downloaded, r.failed.len()), (198, 2), "{r:?}");
    assert!(
        r.failed[0].contains("curl exit Some(22): could not resolve"),
        "{r:?}"
    );
    // 2 of 200 missing is max(1, 200/100) = 2: not yet an infrastructure failure.
    assert!(!r.is_infra_failure());
    entries.push(entry("fail3.pdf", b"3"));
    let r = fetch(&entries, &d.join("out"), &opts(curl));
    assert_eq!((r.cached, r.failed.len()), (198, 3), "{r:?}");
    assert!(r.is_infra_failure());
    // Three attempts per failing file (3 files × 3) in the second run.
    let log = std::fs::read_to_string(d.join("log")).unwrap();
    assert_eq!(
        log.lines().filter(|l| l.contains("/fail")).count(),
        6 + 9,
        "{log}"
    );
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn missing_curl_is_a_download_failure() {
    let d = scratch("nocurl");
    let r = fetch(
        &[entry("a.pdf", b"a")],
        &d.join("out"),
        &opts(d.join("no-such-curl")),
    );
    assert_eq!(r.failed.len(), 1, "{r:?}");
    assert!(r.failed[0].contains("cannot run"), "{r:?}");
    assert!(!r.is_infra_failure(), "1 of 1 is within max(1, 0)");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn committed_regress_manifest_matches_the_pinned_sources() {
    let m = Tier::Regress.load(&repo_root()).unwrap();
    assert!(m.entries.len() > 5000, "{}", m.entries.len());
    let mut sorted = m.entries.clone();
    sorted.sort_by(|a, b| a.blob.cmp(&b.blob));
    assert_eq!(sorted, m.entries, "rows are sorted by blob id");
    for e in &m.entries {
        let src = sources::REGRESS
            .iter()
            .find(|s| e.url.starts_with(&format!("{}{}/", s.raw_prefix, s.commit)));
        assert!(src.is_some(), "{} is not from a pinned source", e.url);
        assert!(e.size <= sources::MAX_BUILD_FILE, "{}", e.url);
    }
    // Header source lines follow REGRESS order and their counts add up to the rows.
    let counts: Vec<(String, usize)> = m
        .comments
        .iter()
        .filter_map(|c| c.strip_prefix("source "))
        .map(|c| {
            let name = c.split(' ').next().unwrap().to_string();
            let n = c
                .split(" files=")
                .nth(1)
                .unwrap()
                .split(' ')
                .next()
                .unwrap();
            (name, n.parse().unwrap())
        })
        .collect();
    let names: Vec<&str> = counts.iter().map(|(n, _)| n.as_str()).collect();
    let want: Vec<&str> = sources::REGRESS.iter().map(|s| s.name).collect();
    assert_eq!(names, want);
    assert_eq!(
        counts.iter().map(|(_, n)| n).sum::<usize>(),
        m.entries.len()
    );
    for s in sources::REGRESS {
        let prefix = format!("{}{}/", s.raw_prefix, s.commit);
        let rows = m
            .entries
            .iter()
            .filter(|e| e.url.starts_with(&prefix))
            .count();
        let header = counts.iter().find(|(n, _)| n == s.name).unwrap().1;
        assert_eq!(rows, header, "{}", s.name);
    }
    for s in sources::REGRESS {
        let line = format!("source {} {} {} files=", s.name, s.repo, s.commit);
        assert!(
            m.comments.iter().any(|c| c.starts_with(&line)),
            "header misses {}",
            s.name
        );
    }
    assert_eq!(
        m.comments.last().map(String::as_str),
        Some("columns: git_blob_sha1<TAB>size<TAB>url")
    );
}

#[test]
fn smoke_manifest_parses_with_the_same_rules() {
    let m = Tier::Smoke.load(&repo_root()).unwrap();
    assert!(m.entries.len() > 1000, "{}", m.entries.len());
}

#[test]
fn sources_are_pinned_https_on_allowed_hosts() {
    let mut names = std::collections::HashSet::new();
    for s in sources::REGRESS {
        assert!(names.insert(s.name), "duplicate source name {}", s.name);
        assert!(
            s.name.bytes().all(|b| b.is_ascii_alphanumeric()),
            "{}",
            s.name
        );
        assert_eq!(s.commit.len(), 40, "{}", s.name);
        assert!(
            s.commit
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert!(s.repo.starts_with("https://"), "{}", s.name);
        manifest::check_url(&s.url("x.pdf")).unwrap();
        assert!(s.raw_prefix.ends_with('/'), "{}", s.name);
    }
    for s in sources::REGRESS_ARCHIVES {
        assert!(names.insert(s.name), "duplicate source name {}", s.name);
        assert!(s.name.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert!(s.base.ends_with('/'), "{}", s.name);
        assert!(s.modulus > 0 && s.every > 0, "{}", s.name);
        for n in s.sampled() {
            let row = format!("{}#zip=a.pdf;data=30;csize=1;method=0", s.archive_url(n));
            assert!(manifest::check_url(&row).unwrap().is_some(), "{row}");
        }
    }
}

#[test]
fn select_sorts_then_limits() {
    let rows = vec![
        entry("c.pdf", b"c"),
        entry("a.pdf", b"a"),
        entry("b.pdf", b"b"),
    ];
    let mut sorted: Vec<String> = rows.iter().map(|e| e.blob.clone()).collect();
    sorted.sort();
    let got: Vec<String> = select(rows.clone(), Some(2))
        .into_iter()
        .map(|e| e.blob)
        .collect();
    assert_eq!(got, sorted[..2]);
    assert_eq!(select(rows.clone(), None).len(), 3);
    assert_eq!(select(rows.clone(), Some(0)).len(), 0);
    assert_eq!(select(rows, Some(9)).len(), 3);
}

#[test]
fn exit_codes() {
    let r = |failed: usize, integrity: usize| Report {
        total: 200,
        failed: vec!["x".into(); failed],
        integrity: vec!["y".into(); integrity],
        ..Report::default()
    };
    assert_eq!(r(0, 0).exit_code(), 0);
    assert_eq!(r(2, 0).exit_code(), 0, "2 of 200 is within max(1, 2)");
    assert_eq!(r(3, 0).exit_code(), 75);
    assert_eq!(r(0, 1).exit_code(), 1);
    assert_eq!(r(3, 1).exit_code(), 1, "integrity wins over infrastructure");
}

#[test]
fn concurrent_fetches_of_one_tier_do_not_clash() {
    let d = scratch("concurrent");
    let curl = fake_curl(&d);
    let mut entries = Vec::new();
    for i in 0..40 {
        let name = format!("c{i}.pdf");
        std::fs::write(d.join("serve").join(&name), name.as_bytes()).unwrap();
        entries.push(entry(&name, name.as_bytes()));
    }
    let out = d.join("out");
    let reports: Vec<Report> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..3)
            .map(|_| s.spawn(|| fetch(&entries, &out, &opts(curl.clone()))))
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for r in &reports {
        assert!(r.failed.is_empty() && r.integrity.is_empty(), "{r:?}");
    }
    let names: Vec<_> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 40, "no .part files left: {names:?}");
    std::fs::remove_dir_all(&d).unwrap();
}

/// `is_verified` (what `cargo xtask nightly` runs on): only a regular file with the exact
/// size and blob id; a missing file, one byte more or less, a changed byte, a directory and
/// a FIFO (with no writer, so a blocking open would hang) are refused.
#[test]
fn is_verified_accepts_only_the_exact_file() {
    use jpdf_corpus::fetch::is_verified;
    let d = scratch("verified");
    let bytes = b"%PDF-1.7 verified";
    let e = entry("v.pdf", bytes);
    let p = d.join("out/v.pdf");
    assert!(!is_verified(&p, &e), "missing");
    std::fs::write(&p, bytes).unwrap();
    assert!(is_verified(&p, &e));
    let mut longer = bytes.to_vec();
    longer.push(b'\n');
    std::fs::write(&p, &longer).unwrap();
    assert!(!is_verified(&p, &e), "one byte more");
    std::fs::write(&p, &bytes[..bytes.len() - 1]).unwrap();
    assert!(!is_verified(&p, &e), "one byte less");
    let mut changed = bytes.to_vec();
    changed[0] = b'!';
    std::fs::write(&p, &changed).unwrap();
    assert!(!is_verified(&p, &e), "same size, other bytes");
    std::fs::remove_file(&p).unwrap();
    std::fs::create_dir(&p).unwrap();
    assert!(!is_verified(&p, &e), "a directory");
    std::fs::remove_dir(&p).unwrap();
    let st = std::process::Command::new("mkfifo")
        .arg(&p)
        .status()
        .unwrap();
    assert!(st.success());
    let (tx, rx) = std::sync::mpsc::channel();
    let (p2, e2) = (p.clone(), e.clone());
    std::thread::spawn(move || {
        let _ = tx.send(is_verified(&p2, &e2));
    });
    let r = rx
        .recv_timeout(Duration::from_secs(30))
        .expect("is_verified blocked on the FIFO");
    assert!(!r, "a FIFO");
    std::fs::remove_dir_all(&d).unwrap();
}

/// An archive row for `bytes` stored at `data` in `archive` on the archive host.
#[cfg(test)]
fn member_entry(archive: &str, bytes: &[u8], data: u64, csize: u64, method: Method) -> Entry {
    let m = Member {
        name: "000/000001.pdf".into(),
        data,
        csize,
        method,
    };
    let code = if method == Method::Stored { 0 } else { 8 };
    Entry {
        blob: git_blob_id(bytes),
        size: bytes.len() as u64,
        url: format!(
            "https://digitalcorpora.s3.amazonaws.com/z/{archive}#zip={};data={data};csize={csize};method={code}",
            m.name
        ),
        member: Some(m),
    }
}

/// Archive rows (ADR 0023 item 2): one ranged request without the fragment, a stored and a
/// deflated member decoded into place, cached on the next run; wrong bytes, a short range and
/// a server that ignores the range are integrity failures with nothing left behind.
#[test]
fn archive_members_are_fetched_by_range() {
    use jpdf_traits::{CompressionLevel, Deflate, FlateFormat};
    let d = scratch("archive");
    let curl = fake_curl(&d);
    let stored: &[u8] = b"%PDF-1.4 stored member";
    let file = b"%PDF-1.7 deflated member ".repeat(40);
    let z = jpdf_backends::MinizFlate
        .deflate(
            &file,
            FlateFormat::Raw,
            CompressionLevel::Default,
            &jpdf_traits::DecodeLimits::default(),
        )
        .unwrap();
    // A 30-byte stand-in header before each member, then the member's bytes.
    let mut archive = vec![b'H'; 30];
    archive.extend_from_slice(stored);
    let z_at = archive.len() as u64 + 30;
    archive.extend_from_slice(&[b'H'; 30]);
    archive.extend_from_slice(&z);
    // A tiny deflated member whose compressed bytes outnumber its output (`csize > size`).
    let tiny: &[u8] = b"%P";
    let tz = jpdf_backends::MinizFlate
        .deflate(
            tiny,
            FlateFormat::Raw,
            CompressionLevel::Default,
            &jpdf_traits::DecodeLimits::default(),
        )
        .unwrap();
    assert!(tz.len() > tiny.len(), "{tz:?}");
    let tz_at = archive.len() as u64 + 30;
    archive.extend_from_slice(&[b'H'; 30]);
    archive.extend_from_slice(&tz);
    archive.extend_from_slice(b"PK central directory");
    for name in ["a.zip", "whole.zip"] {
        std::fs::write(d.join("serve").join(name), &archive).unwrap();
    }
    let (sz, zz) = (stored.len() as u64, z.len() as u64);
    let entries = [
        member_entry("a.zip", stored, 30, sz, Method::Stored),
        member_entry("a.zip", &file, z_at, zz, Method::Deflate),
        member_entry("a.zip", tiny, tz_at, tz.len() as u64, Method::Deflate),
    ];
    let out = d.join("out");
    let r = fetch(&entries, &out, &opts(curl.clone()));
    assert_eq!((r.downloaded, r.cached), (3, 0), "{r:?}");
    assert!(r.failed.is_empty() && r.integrity.is_empty(), "{r:?}");
    assert_eq!(
        std::fs::read(out.join(format!("{}.pdf", entries[1].blob))).unwrap(),
        file
    );
    let log = std::fs::read_to_string(d.join("log")).unwrap();
    let want_stored = format!(
        "--max-filesize {sz} --range 30-{} --url https://digitalcorpora.s3.amazonaws.com/z/a.zip",
        30 + sz - 1
    );
    let want_deflated = format!(
        "--max-filesize {zz} --range {z_at}-{} --url https://digitalcorpora.s3.amazonaws.com/z/a.zip",
        z_at + zz - 1
    );
    assert_eq!(
        std::fs::read(out.join(format!("{}.pdf", entries[2].blob))).unwrap(),
        tiny
    );
    assert_eq!(log.lines().count(), 3, "{log}");
    for line in log.lines() {
        assert!(
            line.starts_with("-q --proto =https --proto-redir =https "),
            "{line}"
        );
        assert!(line.contains(" --max-redirs 0 "), "{line}");
        assert!(line.contains(" --location --path-as-is "), "{line}");
        assert!(
            line.ends_with("/a.zip"),
            "the fragment is never sent: {line}"
        );
    }
    assert!(log.contains(&want_stored), "{log}");
    assert!(log.contains(&want_deflated), "{log}");
    // Second run: cached, curl never called.
    std::fs::remove_file(d.join("log")).unwrap();
    let r = fetch(&entries, &out, &opts(curl.clone()));
    assert_eq!((r.downloaded, r.cached), (0, 3), "{r:?}");
    assert!(!d.join("log").exists());

    // Wrong bytes: no retry, nothing left behind.
    let bad_out = d.join("bad");
    std::fs::create_dir_all(&bad_out).unwrap();
    let mut wrong_id = member_entry("a.zip", stored, 30, sz, Method::Stored);
    wrong_id.blob = git_blob_id(b"%PDF-1.4 other member!");
    let bad = [
        wrong_id,
        // The range runs past the archive's end: a short body.
        member_entry(
            "a.zip",
            stored,
            archive.len() as u64 - 5,
            sz,
            Method::Stored,
        ),
        // A server that ignores the range sends the whole archive: cut at csize + 1.
        member_entry("whole.zip", stored, 30, sz, Method::Stored),
        // The deflated member read one byte short: a truncated stream.
        member_entry("a.zip", &file, z_at, zz - 1, Method::Deflate),
    ];
    let r = fetch(&bad, &bad_out, &opts(curl));
    assert_eq!(r.integrity.len(), 4, "{r:?}");
    let has = |want: &str| r.integrity.iter().any(|m| m.contains(want));
    assert!(has("method=0: blob id is"), "{r:?}");
    assert!(
        has(&format!("method=0: compressed size is 5, expected {sz}")),
        "{r:?}"
    );
    assert!(
        has(&format!(
            "whole.zip#zip=000/000001.pdf;data=30;csize={sz};method=0: compressed size is more than {sz}, expected {sz} (stopped after {} bytes)",
            sz + 1
        )),
        "{r:?}"
    );
    assert!(has("method=8: deflate stream is truncated"), "{r:?}");
    let log = std::fs::read_to_string(d.join("log")).unwrap();
    assert_eq!(log.lines().count(), 4, "no retries: {log}");
    assert_eq!(std::fs::read_dir(&bad_out).unwrap().count(), 0);
    std::fs::remove_dir_all(&d).unwrap();
}

/// The URLs of every sampled archive of the regress tier.
fn sampled_archive_urls() -> std::collections::HashSet<String> {
    sources::REGRESS_ARCHIVES
        .iter()
        .flat_map(|s| s.sampled().map(|n| s.archive_url(n)))
        .collect()
}

/// The committed pins parse, pin exactly the sampled archives, and are what `write_pins`
/// writes for them (so `--repin` reproduces the file from the same answers).
#[test]
fn committed_archive_pins_cover_exactly_the_sample() {
    // Read once, as a repository input: the bytes compared are the bytes parsed.
    let input = jpdf_fsio::read_repo_input(
        &repo_root(),
        Path::new(archive::PINS_REL),
        archive::MAX_PINS_BYTES,
    )
    .unwrap();
    let pins = archive::pins_from(&input).unwrap();
    let urls: std::collections::HashSet<String> = pins.iter().map(|p| p.url.clone()).collect();
    assert_eq!(pins.len(), 200);
    assert_eq!(urls, sampled_archive_urls());
    assert_eq!(archive::write_pins(&pins).as_bytes(), input.bytes());
}

/// ADR 0044 Verification for the pins: a symbolic link at the pins file, at
/// `tools/corpus/manifests` and at `tools/corpus`, and a hard link at the pins file, each make
/// `load_pins` fail. Each link leads to a stand-in pins file with one row, which a reader that
/// followed it would return; the same tree without links returns it.
#[test]
fn pins_refuse_a_link_on_their_path() {
    use std::os::unix::fs::symlink;
    let base = scratch("pins-link").canonicalize().unwrap();
    let rel = archive::PINS_REL;
    let make = |name: &str, text: &str| {
        let root = base.join(name);
        std::fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
        std::fs::write(root.join(rel), text).unwrap();
        root
    };
    let row = format!(
        "{}000.zip\t5\t{}\n",
        sources::REGRESS_ARCHIVES[0].base,
        "a".repeat(40)
    );
    let stand_in = make("stand-in", &row);
    assert_eq!(archive::load_pins(&stand_in).unwrap().len(), 1);
    for (i, part) in ["tools/corpus", "tools/corpus/manifests", rel]
        .iter()
        .enumerate()
    {
        let root = make(&format!("link{i}"), "# no pins\n");
        let at = root.join(part);
        if at.is_dir() {
            std::fs::remove_dir_all(&at).unwrap();
        } else {
            std::fs::remove_file(&at).unwrap();
        }
        symlink(stand_in.join(part), &at).unwrap();
        match archive::load_pins(&root) {
            Err(Error::Repo(e)) => assert!(
                matches!(e.kind, jpdf_fsio::ReadErrorKind::Link { .. }),
                "{part}: {e}"
            ),
            other => panic!("{part}: {other:?}"),
        }
    }
    let root = make("hard", "# no pins\n");
    std::fs::hard_link(root.join(rel), base.join("second-name")).unwrap();
    match archive::load_pins(&root) {
        Err(Error::Repo(e)) => assert!(
            matches!(e.kind, jpdf_fsio::ReadErrorKind::HardLinked(2)),
            "{e}"
        ),
        other => panic!("{other:?}"),
    }
    std::fs::remove_dir_all(&base).unwrap();
}

/// The pins cap is inclusive: a pins file of exactly 1 MiB is read, one byte more is refused
/// before parsing; bytes that are not UTF-8 are refused without being quoted.
#[test]
fn the_pins_file_is_read_up_to_one_mebibyte() {
    let root = scratch("pins-cap").canonicalize().unwrap();
    let p = root.join(archive::PINS_REL);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let mut text = format!("#{}\n", "a".repeat((1 << 20) - 2));
    std::fs::write(&p, &text).unwrap();
    assert_eq!(archive::load_pins(&root).unwrap(), []);
    text.insert(0, '#');
    std::fs::write(&p, &text).unwrap();
    match archive::load_pins(&root) {
        Err(Error::Repo(e)) => assert!(
            matches!(e.kind, jpdf_fsio::ReadErrorKind::TooLarge(n) if n == archive::MAX_PINS_BYTES),
            "{e}"
        ),
        other => panic!("{other:?}"),
    }
    std::fs::write(&p, b"# MARKER \xff\n").unwrap();
    let e = archive::load_pins(&root).unwrap_err().to_string();
    assert_eq!(e, format!("build: {}: not UTF-8", archive::PINS_REL));
    std::fs::remove_dir_all(&root).unwrap();
}
