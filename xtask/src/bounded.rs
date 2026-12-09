//! The bounded read of a regular file that follows a symlink at the path (AC.117, audit
//! 0007): `cargo xtask nightly`'s previous results (specs/tooling/nightly.md item 9), `cargo
//! xtask ci linux`'s dashboard snapshot (specs/tooling/dashboard.md) and the web step's
//! results file (`web::read_results`) read through it. Two reads keep rules of their own:
//! `dashboard::read_gates` refuses a symlink at the path itself (`symlink_metadata`), and
//! manifests are read through `jpdf_fsio::read_repo_input` (P29, no link at any component).

use std::io::Read as _;
use std::path::Path;

/// The bytes of the regular file at `path`, at most `cap` of them; `Ok(None)` when nothing is
/// at `path`. A name check first (so a FIFO is refused before an open that could block where
/// `jpdf_fsio::OPEN_FLAGS` is `None`), then [`jpdf_fsio::open_nonblocking`] and the same check
/// from the handle (a swap between the two is refused too). Errors are the bare reason; the
/// caller names the file.
pub fn read_regular(path: &Path, cap: u64) -> Result<Option<Vec<u8>>, String> {
    match std::fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
        Ok(m) if !m.is_file() => return Err("not a regular file".into()),
        Ok(_) => {}
    }
    let f = jpdf_fsio::open_nonblocking(path).map_err(|e| format!("open: {e}"))?;
    if !f.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("not a regular file".into());
    }
    let mut buf = Vec::new();
    f.take(cap.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| format!("read: {e}"))?;
    if u64::try_from(buf.len()).map_or(true, |n| n > cap) {
        return Err(format!("larger than {cap} bytes"));
    }
    Ok(Some(buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_up_to_the_cap_and_refuses_the_rest() {
        let d = std::env::temp_dir().join(format!("xtask-bounded-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("f");
        assert_eq!(read_regular(&f, 10), Ok(None), "nothing there");
        std::fs::write(&f, b"0123456789").unwrap();
        assert_eq!(read_regular(&f, 10), Ok(Some(b"0123456789".to_vec())));
        assert_eq!(read_regular(&f, 9), Err("larger than 9 bytes".to_owned()));
        std::fs::write(&f, b"").unwrap();
        assert_eq!(read_regular(&f, 0), Ok(Some(Vec::new())));
        assert_eq!(read_regular(&d, 10), Err("not a regular file".to_owned()));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
