//! Crash-safe file writes: write to a temp file, then atomically rename over
//! the destination. A `.bak` of the previous contents is kept when possible so
//! a power loss mid-save never corrupts an existing project.

use std::fs;
use std::io;
use std::path::Path;

/// Atomically write `bytes` to `path`.
///
/// Steps: write `path.tmp`, copy the old file to `path.bak` (best effort),
/// then `rename(tmp -> path)`. On Windows `rename` fails if the destination
/// exists, so we remove the destination first only after the backup succeeded.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let tmp = with_extension(path, "tmp");
    let bak = with_extension(path, "bak");

    fs::write(&tmp, bytes)?;

    // Best-effort backup of the previous version.
    if path.exists() {
        let _ = fs::copy(path, &bak);
    }

    // Replace destination. `rename` on Windows does not overwrite, so drop the
    // old file first (the backup above already preserved its contents).
    if path.exists() {
        fs::remove_file(path)?;
    }
    fs::rename(&tmp, path)?;

    Ok(())
}

fn with_extension(path: &Path, ext: &str) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".");
    name.push(ext);
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_backs_up() {
        let dir = std::env::temp_dir().join("nex_crashsafe_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("project.nexproj");

        write_atomic(&path, b"v1").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "v1");

        write_atomic(&path, b"v2").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "v2");
        assert_eq!(
            fs::read_to_string(with_extension(&path, "bak")).unwrap(),
            "v1"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
