//! Exit-code contract of `jpdf-cli` (ops/judge/CONTRACT.md §1). Spec: specs/cli/jpdf-cli.md.

use std::io;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use jpdf_testgen::minimal_pdf;

/// The binary, with the memory variables (specs/core/allocator.md) removed, so a value in the
/// caller's environment can't add a report line or a usage error to these tests.
fn jpdf_cli() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_jpdf-cli"));
    cmd.env_remove("JPDF_MEM_CAP_MIB")
        .env_remove("JPDF_MEM_REPORT");
    cmd
}

fn cli(args: &[&str]) -> io::Result<Output> {
    jpdf_cli().args(args).output()
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// Writes `bytes` to a fresh temp file and returns its path.
fn temp_file(bytes: &[u8]) -> io::Result<PathBuf> {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("jpdf-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{n}.pdf"));
    std::fs::write(&path, bytes)?;
    Ok(path)
}

fn code(o: &Output) -> Option<i32> {
    o.status.code()
}

#[test]
fn info_prints_page_count() -> io::Result<()> {
    for n in [1, 2, 7] {
        let f = temp_file(&minimal_pdf(n))?;
        let o = cli(&["info", f.to_str().unwrap()])?;
        assert_eq!(
            code(&o),
            Some(0),
            "stderr: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&o.stdout),
            format!("{{\"pages\": {n}}}\n")
        );
    }
    let f = temp_file(&minimal_pdf(1))?;
    let o = cli(&["info", f.to_str().unwrap(), "--password", "x"])?;
    assert_eq!(code(&o), Some(0));
    Ok(())
}

#[test]
fn every_other_contract_command_exits_3() -> io::Result<()> {
    let f = temp_file(&minimal_pdf(1))?;
    let f = f.to_str().unwrap();
    let cases: &[&[&str]] = &[
        &["render", f, "--page", "1", "--dpi", "72", "--out", "o.png"],
        &[
            "render",
            f,
            "--page",
            "1",
            "--dpi",
            "72",
            "--out",
            "o.png",
            "--password",
            "p",
        ],
        &["text", f, "--page", "1"],
        &["text", f, "--page", "1", "--password", "p"],
        &[
            "annotate",
            f,
            "--out",
            "o.pdf",
            "--page",
            "1",
            "--kind",
            "highlight",
            "--rect",
            "10,20.5,30,40",
            "--color",
            "255,255,0",
            "--save",
            "incremental",
        ],
        &["rewrite", f, "--out", "o.pdf", "--mode", "full"],
        &[
            "encrypt",
            f,
            "--out",
            "o.pdf",
            "--user-password",
            "u",
            "--owner-password",
            "o",
        ],
        &[
            "fill", f, "--out", "o.pdf", "--field", "a.b", "--value", "v",
        ],
        &[
            "redact", f, "--out", "o.pdf", "--page", "2", "--rect", "0,0,1,1",
        ],
        &[
            "sign",
            f,
            "--out",
            "o.pdf",
            "--p12",
            "k.p12",
            "--p12-password",
            "pw",
            "--field",
            "Sig1",
        ],
        &["verify-signatures", f],
        // Flags in any order, FILE last.
        &["text", "--page", "1", f],
    ];
    for args in cases {
        let o = cli(args)?;
        assert_eq!(code(&o), Some(3), "{args:?}");
        assert!(o.stdout.is_empty(), "{args:?}");
        assert!(!o.stderr.is_empty(), "{args:?}");
    }
    Ok(())
}

#[test]
fn argument_errors_exit_2_with_empty_stdout() -> io::Result<()> {
    let cases: &[&[&str]] = &[
        &[],
        &["bogus", "f.pdf"],
        &["info"],
        &["info", "a.pdf", "b.pdf"],
        &["info", "a.pdf", "--password"],
        &["info", "a.pdf", "--page", "1"],
        &["info", "a.pdf", "--password", "a", "--password", "b"],
        &["render", "a.pdf", "--page", "1", "--dpi", "72"],
        &[
            "render", "a.pdf", "--page", "0", "--dpi", "72", "--out", "o",
        ],
        &[
            "render", "a.pdf", "--page", "-1", "--dpi", "72", "--out", "o",
        ],
        &["render", "a.pdf", "--page", "1", "--dpi", "0", "--out", "o"],
        &[
            "render", "a.pdf", "--page", "1", "--dpi", "99999", "--out", "o",
        ],
        &["text", "a.pdf", "--page", "x"],
        &[
            "annotate",
            "a.pdf",
            "--out",
            "o",
            "--page",
            "1",
            "--kind",
            "ink",
            "--rect",
            "0,0,1,1",
            "--color",
            "1,2,3",
            "--save",
            "incremental",
        ],
        &[
            "annotate",
            "a.pdf",
            "--out",
            "o",
            "--page",
            "1",
            "--kind",
            "highlight",
            "--rect",
            "0,0,1",
            "--color",
            "1,2,3",
            "--save",
            "incremental",
        ],
        &[
            "annotate",
            "a.pdf",
            "--out",
            "o",
            "--page",
            "1",
            "--kind",
            "highlight",
            "--rect",
            "0,0,1,NaN",
            "--color",
            "1,2,3",
            "--save",
            "incremental",
        ],
        &[
            "annotate",
            "a.pdf",
            "--out",
            "o",
            "--page",
            "1",
            "--kind",
            "highlight",
            "--rect",
            "0,0,1,1",
            "--color",
            "1,2,256",
            "--save",
            "incremental",
        ],
        &[
            "annotate",
            "a.pdf",
            "--out",
            "o",
            "--page",
            "1",
            "--kind",
            "highlight",
            "--rect",
            "0,0,1,1",
            "--color",
            "1,2,3",
            "--save",
            "full",
        ],
        &["rewrite", "a.pdf", "--out", "o", "--mode", "incremental"],
        &["encrypt", "a.pdf", "--out", "o", "--user-password", "u"],
        &["verify-signatures", "a.pdf", "--out", "o"],
    ];
    for args in cases {
        let o = cli(args)?;
        assert_eq!(code(&o), Some(2), "{args:?}");
        assert!(o.stdout.is_empty(), "{args:?}");
        assert!(!o.stderr.is_empty(), "{args:?}");
    }
    Ok(())
}

/// A file cut after its `startxref` keyword (the offset missing) was exit 2 until #1032; its
/// objects are all there, so the rebuild opens it, and a damaged file the rebuild opens exits 0
/// (ADR 0021 point 6; specs/core/rebuild.md).
#[test]
fn a_file_cut_after_its_objects_is_rebuilt() -> io::Result<()> {
    let valid = minimal_pdf(3);
    let f = temp_file(&valid[..valid.len() - 10])?;
    let o = cli(&["info", f.to_str().unwrap()])?;
    assert_eq!(code(&o), Some(0), "{o:?}");
    assert_eq!(String::from_utf8_lossy(&o.stdout), "{\"pages\": 3}\n");
    Ok(())
}

/// A file with no `startxref` whose newest trailer has an `/Encrypt` value: the rebuild refuses
/// it (a rebuilt document is never decrypted, specs/core/rebuild.md item 5), so `info` exits 3
/// as for any encrypted document. Near miss: the same trailer without `/Encrypt` is rebuilt
/// (exit 0).
#[test]
fn a_rebuild_that_finds_encrypt_exits_3() -> io::Result<()> {
    let valid = minimal_pdf(1);
    let cut = valid
        .windows(9)
        .position(|w| w == b"startxref")
        .expect("a startxref");
    for (extra, want) in [("/Encrypt 9 0 R", 3), ("", 0)] {
        let mut bytes = valid[..cut].to_vec();
        bytes.extend(format!("trailer\n<< /Root 1 0 R {extra} >>\n%%EOF\n").as_bytes());
        let f = temp_file(&bytes)?;
        let o = cli(&["info", f.to_str().unwrap()])?;
        assert_eq!(code(&o), Some(want), "{extra}: {o:?}");
        assert_eq!(o.stdout.is_empty(), want != 0, "{extra}: {o:?}");
    }
    Ok(())
}

#[test]
fn bad_input_files_exit_2_or_3() -> io::Result<()> {
    let valid = minimal_pdf(3);
    let mut inputs: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"not a pdf at all".to_vec(),
        vec![0u8; 10_000],
        valid[..valid.len() / 2].to_vec(),
    ];
    // An xref stream: valid PDF, not implemented yet.
    inputs.push(b"%PDF-1.7\n1 0 obj\n<</Type/XRef>>\nendobj\nstartxref\n9\n%%EOF\n".to_vec());
    for bytes in &inputs {
        let f = temp_file(bytes)?;
        let o = cli(&["info", f.to_str().unwrap()])?;
        assert!(
            matches!(code(&o), Some(2 | 3)),
            "{:?}: {o:?}",
            String::from_utf8_lossy(bytes)
        );
        assert!(o.stdout.is_empty());
    }
    let o = cli(&["info", "/nonexistent/jpdf/missing.pdf"])?;
    assert_eq!(code(&o), Some(2));
    let dir = std::env::temp_dir();
    let o = cli(&["info", dir.to_str().unwrap()])?;
    assert_eq!(code(&o), Some(2));
    Ok(())
}

/// Default `Limits::max_file_size`, the bound `info` applies before reading.
fn max_file_size() -> io::Result<u64> {
    u64::try_from(jpdf_engine::Limits::default().max_file_size).map_err(io::Error::other)
}

/// A sparse file of `len` bytes that its owner may write but not read.
#[cfg(unix)]
fn write_only_sparse(len: u64) -> io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = temp_file(b"")?;
    let f = std::fs::File::options().write(true).open(&path)?;
    f.set_len(len)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o200))?;
    Ok(path)
}

/// Issue #77: the size is checked from `stat` before the file is opened, so an oversized file
/// is never read. The file is write-only: an implementation that opens (or reads) before
/// checking reports "Permission denied" instead of the limit. At exactly the limit the size
/// check passes and the open is what fails.
#[cfg(unix)]
#[test]
fn oversized_file_is_rejected_before_opening() -> io::Result<()> {
    let max = max_file_size()?;
    let over = write_only_sparse(max + 1)?;
    let at = write_only_sparse(max)?;
    let o = cli(&["info", over.to_str().unwrap()])?;
    // Running as root, permissions don't stop the open: the ordering proof below needs a
    // normal user (as root the CLI would read 512 MiB), but the limit message holds either way.
    let enforced = std::fs::File::open(&at).is_err();
    let at_o = if enforced {
        Some(cli(&["info", at.to_str().unwrap()])?)
    } else {
        None
    };
    std::fs::remove_file(&over)?;
    std::fs::remove_file(&at)?;
    assert_eq!(code(&o), Some(2), "{o:?}");
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        "jpdf-cli: limit exceeded: file size\n"
    );
    assert!(o.stdout.is_empty());
    if let Some(at_o) = at_o {
        assert_eq!(code(&at_o), Some(2), "{at_o:?}");
        let err = String::from_utf8_lossy(&at_o.stderr);
        assert!(
            err.starts_with("jpdf-cli: cannot read ") && err.contains("ermission denied"),
            "{err}"
        );
    } else {
        eprintln!("at-limit ordering check skipped: permissions are not enforced for root");
    }
    Ok(())
}

/// Issue #77: a FIFO with no writer used to block `info` forever in `open`. It must exit 2 at
/// once, without reading. Character devices are refused the same way (`/dev/zero` never ends).
/// The `O_NONBLOCK` open behind the `stat` check is tested in `src/main.rs`.
#[cfg(unix)]
#[test]
fn fifo_and_devices_exit_2_without_blocking() -> io::Result<()> {
    use std::time::{Duration, Instant};
    let fifo = temp_file(b"")?;
    std::fs::remove_file(&fifo)?;
    let made = Command::new("mkfifo").arg(&fifo).status()?;
    assert!(made.success());
    let dir = fifo.with_extension("dir");
    std::fs::create_dir_all(&dir)?;
    for path in [
        fifo.to_str().unwrap(),
        dir.to_str().unwrap(),
        "/dev/null",
        "/dev/zero",
    ] {
        let mut child = jpdf_cli()
            .args(["info", path])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        let start = Instant::now();
        while child.try_wait()?.is_none() {
            if start.elapsed() > Duration::from_secs(20) {
                child.kill()?;
                panic!("jpdf-cli info {path} hung");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let o = child.wait_with_output()?;
        assert_eq!(code(&o), Some(2), "{path}: {o:?}");
        assert!(o.stdout.is_empty());
        assert_eq!(
            String::from_utf8_lossy(&o.stderr),
            format!("jpdf-cli: cannot read {path:?}: not a regular file\n")
        );
    }
    std::fs::remove_file(&fifo)?;
    std::fs::remove_dir(&dir)?;
    Ok(())
}

/// A character that ends a line or moves the cursor when stderr is shown.
fn breaks_a_line(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// Issue #557: every failure prints exactly one stderr line, even when the path or flag it
/// names holds a line break. The user text is shown quoted, with the break escaped: a missing
/// file, an unknown flag, and a directory (not a regular file), each with LF, CR and U+2028.
#[cfg(unix)]
#[test]
fn user_text_with_a_line_break_stays_on_one_line() -> io::Result<()> {
    let base = temp_file(b"")?;
    std::fs::remove_file(&base)?;
    let pdf = temp_file(&minimal_pdf(1))?;
    let pdf = pdf.to_str().unwrap();
    for brk in ["\n", "\r", "\u{2028}"] {
        let shown = format!("{brk:?}");
        let shown = shown.trim_matches('"');
        let missing = base.with_extension(format!("no{brk}such"));
        let missing = missing.to_str().unwrap();
        let dir = base.with_extension(format!("d{brk}ir"));
        std::fs::create_dir_all(&dir)?;
        let dir = dir.to_str().unwrap();
        let flag = format!("--foo{brk}bar");
        let cases: [(&[&str], String); 3] = [
            (
                &["info", missing],
                format!("jpdf-cli: cannot read {missing:?}: No such file or directory"),
            ),
            (
                &["info", pdf, &flag],
                format!("jpdf-cli: info: unknown flag \"--foo{shown}bar\""),
            ),
            (
                &["info", dir],
                format!("jpdf-cli: cannot read {dir:?}: not a regular file"),
            ),
        ];
        for (args, want) in cases {
            let o = cli(args)?;
            let err = String::from_utf8_lossy(&o.stderr);
            assert_eq!(code(&o), Some(2), "{args:?}: {err}");
            assert!(o.stdout.is_empty(), "{args:?}");
            assert!(want.contains(shown), "{want}");
            assert!(!want.contains(brk), "{want}");
            assert!(err.starts_with(&want), "{args:?}: {err:?} vs {want:?}");
            let body = err.strip_suffix('\n').unwrap_or_else(|| panic!("{err:?}"));
            assert!(!body.contains(breaks_a_line), "{args:?}: {err:?}");
            // The missing-file line ends with the OS error text; the others are known in full.
            if args.get(1) != Some(&missing) {
                assert_eq!(body, want, "{args:?}");
            }
        }
        std::fs::remove_dir(dir)?;
    }
    Ok(())
}

/// R1.1 of PR #737: a flag given as `--name=value` is an unknown flag, and its message names it
/// only up to the `=`, so a password given that way never reaches stderr (P12). The near miss
/// without `=` is still shown in full; a non-UTF-8 value after `=` is cut the same way.
#[cfg(unix)]
#[test]
fn a_flag_value_after_equals_is_never_shown() -> io::Result<()> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let pdf = temp_file(&minimal_pdf(1))?;
    // The `=` inside the marker pins the cut at the first `=` (R2.2 of PR #737).
    let marker = "hunter2=marker";
    for (cmd, flag) in [
        ("info", "password"),
        ("encrypt", "user-password"),
        ("encrypt", "owner-password"),
        ("sign", "p12-password"),
        ("sign", "p12"),
        ("info", "out"),
    ] {
        let arg = format!("--{flag}={marker}");
        let o = cli(&[cmd, pdf.to_str().unwrap(), &arg])?;
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(code(&o), Some(2), "{err}");
        assert_eq!(
            err,
            format!("jpdf-cli: {cmd}: unknown flag \"--{flag}=…\"\n")
        );
        assert!(!err.contains(marker), "{err}");
    }
    // Before the command, it is an unknown command, named the same way (R2.1 of PR #737).
    let arg = format!("--password={marker}");
    let o = cli(&[&arg, "info", pdf.to_str().unwrap()])?;
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(code(&o), Some(2), "{err}");
    assert!(
        err.starts_with("jpdf-cli: unknown command \"--password=…\"; usage: "),
        "{err}"
    );
    assert!(!err.contains(marker), "{err}");
    // The same before the command for another flag and for a value that is not UTF-8 (S3.1 of
    // PR #737).
    let p12 = format!("--p12-password={marker}");
    let user = format!("--user-password={marker}");
    let owner = format!("--owner-password={marker}");
    let mut bad_first = format!("--password={marker}").into_bytes();
    bad_first.push(0xff);
    for (first, cmd, name) in [
        (OsStr::new(&p12), "sign", "--p12-password"),
        (OsStr::new(&user), "encrypt", "--user-password"),
        (OsStr::new(&owner), "encrypt", "--owner-password"),
        (OsStr::from_bytes(&bad_first), "info", "--password"),
    ] {
        let o = jpdf_cli().arg(first).arg(cmd).arg(&pdf).output()?;
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(code(&o), Some(2), "{err}");
        assert!(o.stdout.is_empty(), "{o:?}");
        assert_eq!(
            err,
            format!(
                "jpdf-cli: unknown command \"{name}=…\"; usage: jpdf-cli <info|render|text|annotate|rewrite|encrypt|fill|redact|sign|verify-signatures> FILE [--flag VALUE]... (see ops/judge/CONTRACT.md)\n"
            )
        );
    }
    // A first argument without `--` is shown in full, `=` included.
    let o = cli(&["in=fo", pdf.to_str().unwrap()])?;
    assert!(
        String::from_utf8_lossy(&o.stderr).starts_with("jpdf-cli: unknown command \"in=fo\"; "),
        "{o:?}"
    );
    let o = cli(&["info", pdf.to_str().unwrap(), "--pass-word"])?;
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        "jpdf-cli: info: unknown flag \"--pass-word\"\n"
    );
    // A byte that is not UTF-8 before the `=` stays escaped in the name (S2.1 of PR #737).
    let o = jpdf_cli()
        .arg("info")
        .arg(&pdf)
        .arg(OsStr::from_bytes(b"--bad\xff=hunter2=marker"))
        .output()?;
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        "jpdf-cli: flag \"--bad\\xFF=…\" is not valid UTF-8\n"
    );
    // A `"` right before the `=` keeps its escape: only the closing quote of the name's `{:?}`
    // is dropped, so trimming every trailing `"` would leave a stray `\` (S4.2 of PR #737, #738).
    let quoted = format!("--bad\"={marker}");
    let o = cli(&["info", pdf.to_str().unwrap(), &quoted])?;
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(code(&o), Some(2), "{err}");
    assert_eq!(err, "jpdf-cli: info: unknown flag \"--bad\\\"=…\"\n");
    let o = cli(&[&quoted, "info", pdf.to_str().unwrap()])?;
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(code(&o), Some(2), "{err}");
    assert!(
        err.starts_with("jpdf-cli: unknown command \"--bad\\\"=…\"; usage: "),
        "{err}"
    );
    assert!(!err.contains(marker), "{err}");
    let mut bad = b"--password=".to_vec();
    bad.extend_from_slice(marker.as_bytes());
    bad.push(0xff);
    let o = jpdf_cli()
        .arg("info")
        .arg(&pdf)
        .arg(OsStr::from_bytes(&bad))
        .output()?;
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(code(&o), Some(2), "{err}");
    assert_eq!(err, "jpdf-cli: flag \"--password=…\" is not valid UTF-8\n");
    std::fs::remove_file(&pdf)?;
    Ok(())
}

/// R4.1 of PR #737 (#738): on Windows a flag name holding an unpaired surrogate keeps its `{:?}`
/// escape (`\u{d800}`), not a lossy U+FFFD, after the command and before it, and the value after
/// `=` is still never shown. No CI runner is Windows, so it never runs there: #738 checked it
/// builds by hand with `cargo check --tests --target x86_64-pc-windows-gnu`.
#[cfg(windows)]
#[test]
fn a_windows_flag_name_keeps_its_surrogate_escape() -> io::Result<()> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    let pdf = temp_file(&minimal_pdf(1))?;
    let mut wide: Vec<u16> = "--bad".encode_utf16().collect();
    wide.push(0xD800);
    wide.extend("=hunter2=marker".encode_utf16());
    let o = jpdf_cli()
        .arg("info")
        .arg(&pdf)
        .arg(OsString::from_wide(&wide))
        .output()?;
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(code(&o), Some(2), "{err}");
    assert_eq!(
        err,
        "jpdf-cli: flag \"--bad\\u{d800}=…\" is not valid UTF-8\n"
    );
    // Before the command it is an unknown command, named the same way (R1.2 of PR #1268).
    let o = jpdf_cli()
        .arg(OsString::from_wide(&wide))
        .arg("info")
        .arg(&pdf)
        .output()?;
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(code(&o), Some(2), "{err}");
    assert!(
        err.starts_with("jpdf-cli: unknown command \"--bad\\u{d800}=…\"; usage: "),
        "{err}"
    );
    assert!(!err.contains("marker"), "{err}");
    std::fs::remove_file(&pdf)?;
    Ok(())
}

/// S1.2 of PR #737: a path that is not UTF-8 is shown as Rust's `{:?}` shows it, the bad byte
/// as `\xFF` (not a lossy U+FFFD), and on one line with a line break escaped next to it.
#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_shown_escaped() -> io::Result<()> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let base = temp_file(b"")?;
    std::fs::remove_file(&base)?;
    let mut bytes = base.as_os_str().as_bytes().to_vec();
    bytes.extend_from_slice(b".a\xff\nb");
    let o = jpdf_cli()
        .arg("info")
        .arg(OsStr::from_bytes(&bytes))
        .output()?;
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(code(&o), Some(2), "{err}");
    let shown = format!("{:?}", base.as_os_str());
    let shown = shown.strip_suffix('"').unwrap_or_else(|| panic!("{shown}"));
    assert_eq!(
        err,
        format!(
            "jpdf-cli: cannot read {shown}.a\\xFF\\nb\": No such file or directory (os error 2)\n"
        )
    );
    Ok(())
}

/// A one-page file built from `objs` (object 1 the catalog) and extra trailer entries.
fn built(objs: &[Vec<u8>], trailer_extra: &[u8]) -> io::Result<PathBuf> {
    let objs: Vec<&[u8]> = objs.iter().map(Vec::as_slice).collect();
    temp_file(&jpdf_testgen::classic_pdf(&objs, trailer_extra))
}

/// A complete one-page file whose only cross-reference section is a cross-reference stream
/// (ISO 32000-2 §7.5.8): catalog (1), page tree (2), page (3) and the stream (4), whose
/// dictionary is also the trailer (`/Root`, `/Size`) and whose `/W [1 4 2]` entries list every
/// object, the stream included. `extra` goes into that dictionary.
fn xref_stream_pdf(extra: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for body in [
        &b"<< /Type /Catalog /Pages 2 0 R >>"[..],
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << >> >>",
    ] {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    }
    let xref_at = out.len();
    offsets.push(xref_at);
    let mut entries = vec![0u8, 0, 0, 0, 0, 0xFF, 0xFF];
    for o in &offsets {
        entries.push(1);
        entries.extend(u32::try_from(*o).unwrap_or(u32::MAX).to_be_bytes());
        entries.extend([0, 0]);
    }
    out.extend(
        format!(
            "4 0 obj\n<< /Type /XRef /Size 5 /W [1 4 2] /Root 1 0 R {extra}/Length {} >>\nstream\n",
            entries.len()
        )
        .as_bytes(),
    );
    out.extend(&entries);
    out.extend(format!("\nendstream\nendobj\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    out
}

/// The one-page file of [`xref_stream_pdf`] with its catalog, page tree and page compressed
/// (ISO 32000-2 §7.5.7): they are objects 0 to 2 of the object stream 5, which the
/// cross-reference stream (4) lists in use, with the stream itself. `extra` goes into the object
/// stream's dictionary.
fn objstm_pdf(extra: &str) -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << >> >>",
    ];
    let (mut table, mut body) = (String::new(), String::new());
    for (num, text) in (1..).zip(objects) {
        table.push_str(&format!("{num} {} ", body.len()));
        body.push_str(text);
        body.push('\n');
    }
    let mut out = b"%PDF-1.7\n".to_vec();
    let objstm_at = out.len();
    out.extend(
        format!(
            "5 0 obj\n<< /Type /ObjStm /N 3 /First {} {extra}/Length {} >>\nstream\n{table}{body}\nendstream\nendobj\n",
            table.len(),
            table.len().saturating_add(body.len())
        )
        .as_bytes(),
    );
    let xref_at = out.len();
    let mut entries = vec![0u8, 0, 0, 0, 0, 0xFF, 0xFF];
    for index in 0..3u16 {
        entries.push(2);
        entries.extend(5u32.to_be_bytes());
        entries.extend(index.to_be_bytes());
    }
    for at in [xref_at, objstm_at] {
        entries.push(1);
        entries.extend(u32::try_from(at).unwrap_or(u32::MAX).to_be_bytes());
        entries.extend([0, 0]);
    }
    out.extend(
        format!(
            "4 0 obj\n<< /Type /XRef /Size 6 /W [1 4 2] /Root 1 0 R /Length {} >>\nstream\n",
            entries.len()
        )
        .as_bytes(),
    );
    out.extend(&entries);
    out.extend(format!("\nendstream\nendobj\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    out
}

/// #559 item 8: each kind of engine error gets its own exit code and stderr line
/// (specs/cli/jpdf-cli.md, Errors): unsupported structure 3 (`/Encrypt`, a nested page tree, a
/// filtered cross-reference stream, #575), a limit or a malformed file 2.
#[test]
fn engine_errors_map_to_their_exit_codes() -> io::Result<()> {
    let tree = jpdf_testgen::page_tree(1);
    let with_kid = |kid: &[u8]| {
        let mut objs = tree.clone();
        objs[2] = kid.to_vec();
        objs
    };
    let mut deep = tree.clone();
    deep[0] = [
        &b"<< /Type /Catalog /Pages 2 0 R /X "[..],
        &[b'['; 300],
        &[b']'; 300],
        b" >>",
    ]
    .concat();
    let cases = [
        (
            built(&tree, b"/Encrypt 9 0 R")?,
            3,
            "not implemented: encrypted documents",
        ),
        (
            built(&with_kid(b"<< /Type /Pages /Kids [] /Count 0 >>"), b"")?,
            3,
            "not implemented: nested page trees",
        ),
        (built(&deep, b"")?, 2, "limit exceeded: nesting depth"),
        (
            built(&with_kid(b"<< /Type /Foo >>"), b"")?,
            2,
            "malformed PDF: page tree kid has no valid /Type",
        ),
        (
            // The same file unfiltered opens (below); the bytes after `/Filter` aren't decoded.
            temp_file(&xref_stream_pdf("/Filter /FlateDecode "))?,
            3,
            "not implemented: filtered cross-reference streams",
        ),
        (
            // #576 part 1: the same for an object stream holding the catalog.
            temp_file(&objstm_pdf("/Filter /FlateDecode "))?,
            3,
            "not implemented: filtered object streams",
        ),
    ];
    for (f, want, line) in cases {
        let o = cli(&["info", f.to_str().unwrap()])?;
        assert_eq!(code(&o), Some(want), "{line}: {o:?}");
        assert!(o.stdout.is_empty(), "{line}");
        assert_eq!(
            String::from_utf8_lossy(&o.stderr),
            format!("jpdf-cli: {line}\n")
        );
    }
    // #575: a file whose only section is an unfiltered cross-reference stream opens.
    let f = temp_file(&xref_stream_pdf(""))?;
    let o = cli(&["info", f.to_str().unwrap()])?;
    assert_eq!(code(&o), Some(0), "{o:?}");
    assert_eq!(String::from_utf8_lossy(&o.stdout), "{\"pages\": 1}\n");
    // #576 part 1: and one whose catalog, page tree and page are in an unfiltered object stream.
    let f = temp_file(&objstm_pdf(""))?;
    let o = cli(&["info", f.to_str().unwrap()])?;
    assert_eq!(code(&o), Some(0), "{o:?}");
    assert_eq!(String::from_utf8_lossy(&o.stdout), "{\"pages\": 1}\n");
    // #559 item 1, end to end, P22 (#976): the last of two `/Type` keys decides, as qpdf, mutool
    // and pdfinfo read it (before #976, the first), so this kid is a page...
    let f = built(&with_kid(b"<< /Type /Pages /Type /Page >>"), b"")?;
    let o = cli(&["info", f.to_str().unwrap()])?;
    assert_eq!(code(&o), Some(0), "{o:?}");
    assert_eq!(String::from_utf8_lossy(&o.stdout), "{\"pages\": 1}\n");
    // ... and this one a node, which the flat walk doesn't read (exit 3).
    let f = built(&with_kid(b"<< /Type /Page /Type /Pages >>"), b"")?;
    let o = cli(&["info", f.to_str().unwrap()])?;
    assert_eq!(code(&o), Some(3), "{o:?}");
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        "jpdf-cli: not implemented: nested page trees\n"
    );
    Ok(())
}

/// #559 item 9: `--dpi` is exact at both ends of 1..=2400 and `--color` takes exactly three
/// components in 0..=255. An accepted value reaches the command (exit 3, not implemented); a
/// refused one is an argument error (exit 2).
#[test]
fn dpi_and_color_bounds_are_exact() -> io::Result<()> {
    let f = temp_file(&minimal_pdf(1))?;
    let f = f.to_str().unwrap();
    for (dpi, want) in [("1", 3), ("2400", 3), ("2401", 2), ("0", 2)] {
        let o = cli(&["render", f, "--page", "1", "--dpi", dpi, "--out", "o"])?;
        assert_eq!(code(&o), Some(want), "--dpi {dpi}: {o:?}");
    }
    for (color, want) in [
        ("0,0,0", 3),
        ("255,255,255", 3),
        // Three distinct, non-edge components (#750, S3.11 of PR #749).
        ("1,2,3", 3),
        ("1,2", 2),
        ("1,2,3,4", 2),
        ("-1,0,0", 2),
        ("0,-1,0", 2),
        ("0,0,-1", 2),
        ("256,0,0", 2),
        ("0,256,0", 2),
        ("0,0,256", 2),
        ("1,2,3,", 2),
    ] {
        let o = cli(&[
            "annotate",
            f,
            "--out",
            "o",
            "--page",
            "1",
            "--kind",
            "highlight",
            "--rect",
            "0,0,1,1",
            "--color",
            color,
            "--save",
            "incremental",
        ])?;
        assert_eq!(code(&o), Some(want), "--color {color}: {o:?}");
        let refused = "jpdf-cli: --color: expected R,G,B with each in 0..=255\n";
        assert_eq!(
            String::from_utf8_lossy(&o.stderr) == refused,
            want == 2,
            "{color}"
        );
    }
    Ok(())
}
