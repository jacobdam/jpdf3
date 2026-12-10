//! specs/tooling/fsio.md "Tests".
#![forbid(unsafe_code)]

use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

#[cfg(test)]
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("fsio-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The Linux architectures whose flags are known (the generic `<fcntl.h>` values).
const LINUX_KNOWN: bool = cfg!(all(
    target_os = "linux",
    any(
        target_arch = "x86_64",
        target_arch = "x86",
        target_arch = "aarch64",
        target_arch = "arm",
        target_arch = "riscv64",
        target_arch = "powerpc64",
        target_arch = "s390x"
    )
));

/// The flags are known on the targets CI and the owner's machine run, and `OPEN_FLAGS_KNOWN`
/// (which the other packages' FIFO tests read) holds on exactly those targets.
#[test]
fn flags_are_known_on_ci_targets() {
    assert_eq!(
        jpdf_fsio::OPEN_FLAGS_KNOWN,
        cfg!(target_os = "macos") || LINUX_KNOWN
    );
    if cfg!(target_os = "macos") {
        assert_eq!(jpdf_fsio::OPEN_FLAGS, Some(0x0004));
    } else if LINUX_KNOWN {
        // Every listed architecture, so the FIFO tests never skip on one of them.
        assert_eq!(jpdf_fsio::OPEN_FLAGS, Some(0o4000 | 0o400));
    }
}

/// A regular file opens and reads in full (the flags don't change regular-file reads).
#[test]
fn regular_files_read_normally() {
    let f = scratch("regular").join("data");
    let data: Vec<u8> = (0..=255u8).cycle().take(200_000).collect();
    fs::write(&f, &data).unwrap();
    let mut file = jpdf_fsio::open_nonblocking(&f).unwrap();
    assert!(file.metadata().unwrap().is_file());
    let mut got = Vec::new();
    file.read_to_end(&mut got).unwrap();
    assert_eq!(got, data);
    // The open is read-only: a write through the handle fails and the file is unchanged.
    assert!(file.write_all(b"x").is_err());
    assert_eq!(fs::read(&f).unwrap(), data);
    // A missing path is an ordinary open error.
    let e = jpdf_fsio::open_nonblocking(&f.with_file_name("missing")).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
}

/// Opening a FIFO with no writer blocks without `O_NONBLOCK`, so a wrong flag value hangs
/// here and fails the timeout. The opened handle reports a FIFO, which callers refuse.
/// Skipped where [`jpdf_fsio::OPEN_FLAGS`] is `None` (a plain open blocks there by design),
/// but never on macOS or a listed Linux architecture: a filtered run of this test alone
/// fails there if the flags regressed to `None`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn open_never_blocks_on_a_fifo() {
    if jpdf_fsio::OPEN_FLAGS.is_none() {
        if cfg!(target_os = "macos") || LINUX_KNOWN {
            panic!("OPEN_FLAGS is None on a target whose flags are known");
        }
        return;
    }
    let fifo = scratch("fifo").join("fifo");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    // The FIFO's device and inode, taken before the open: an opener that replaced the path
    // with another FIFO would report that one's.
    let made = {
        use std::os::unix::fs::MetadataExt as _;
        let m = fs::symlink_metadata(&fifo).unwrap();
        (m.dev(), m.ino())
    };
    let (tx, rx) = mpsc::channel();
    let path = fifo.clone();
    std::thread::spawn(move || {
        // The handle is read-only here too: a one-byte write through it fails (an `O_RDWR`
        // open of a FIFO would also return at once on Linux, and its write would succeed).
        let kind = jpdf_fsio::open_nonblocking(&path).and_then(|mut f| {
            use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
            let m = f.metadata()?;
            // The very FIFO the test made: its device and inode from before the open.
            let same = (m.dev(), m.ino()) == made;
            let write_failed = f.write(b"x").is_err();
            Ok((m.file_type().is_fifo() && same, write_failed))
        });
        let _ = tx.send(kind.map_err(|e| e.to_string()));
    });
    let got = rx.recv_timeout(Duration::from_secs(10));
    // On a timeout the reader thread stays blocked in its open; it ends with the test
    // process (nothing can unblock it once the FIFO is removed below).
    let _ = fs::remove_file(&fifo);
    let got = got.expect("open of a FIFO blocked");
    // The handle is the test's FIFO itself (not another FIFO or non-regular file), and
    // read-only.
    assert_eq!(got, Ok((true, true)));
}
