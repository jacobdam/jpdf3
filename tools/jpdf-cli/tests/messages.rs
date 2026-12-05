//! The exact stderr line `jpdf-cli info` prints for an engine error (ops/judge/CONTRACT.md §1,
//! specs/cli/jpdf-cli.md): the `EngineError` text after a `jpdf-cli: ` prefix (#87 item 7).

use std::fs::{DirBuilder, OpenOptions};
use std::io;
use std::process::Command;

/// The binary, with the memory variables (specs/core/allocator.md) removed, so a value in the
/// caller's environment can't add a report line or a usage error to these tests.
fn jpdf_cli() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_jpdf-cli"));
    cmd.env_remove("JPDF_MEM_CAP_MIB")
        .env_remove("JPDF_MEM_REPORT");
    cmd
}

#[test]
fn empty_file_prints_the_engine_error_line() -> io::Result<()> {
    // A directory of our own under Cargo's per-target temporary directory (not the shared system
    // one). `create` fails if it already exists, so we never write into or remove someone
    // else's directory, and the file is created exclusively inside it.
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("jpdf-cli-messages-{}", std::process::id()));
    DirBuilder::new().create(&dir)?;
    let path = dir.join("empty.pdf");
    if let Err(e) = OpenOptions::new().write(true).create_new(true).open(&path) {
        std::fs::remove_dir(&dir)?;
        return Err(e);
    }
    let o = jpdf_cli().arg("info").arg(&path).output();
    std::fs::remove_file(&path)?;
    std::fs::remove_dir(&dir)?;
    let o = o?;
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty(), "{o:?}");
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        "jpdf-cli: malformed PDF: startxref not found at byte 0\n"
    );
    Ok(())
}
