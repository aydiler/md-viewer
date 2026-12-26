//! Paths as people write them (devlog 286).
//!
//! On Windows `Path::canonicalize` returns the long form `\\?\C:\Notes\a.md`.
//! Few programs take it, browsers find nothing behind a link made from it,
//! and it is not equal to the `C:\Notes\a.md` a folder listing gives.

use std::io;
use std::path::{Path, PathBuf};

pub(crate) trait Canonical {
    /// `Path::canonicalize`, on Windows without the `\\?\` wherever the path
    /// means the same without it.
    fn canonical(&self) -> io::Result<PathBuf>;
}

impl Canonical for Path {
    fn canonical(&self) -> io::Result<PathBuf> {
        dunce::canonicalize(self)
    }
}

/// `path` as `canonical` gives it: for the long form in state saved by 0.3.22
/// and before.
pub(crate) fn make_plain(path: &mut PathBuf) {
    let plain = dunce::simplified(path);
    if plain.as_os_str() != path.as_os_str() {
        *path = plain.to_path_buf();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_canonical_path_is_one_a_person_would_write() {
        let dir = std::env::temp_dir().join(format!("mdv-plain-paths-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.md"), "a").unwrap();
        let path = dir.join("sub").join("..").join("a.md").canonical().unwrap();
        assert!(path.ends_with("a.md"));
        assert!(!path.to_string_lossy().starts_with(r"\\?\"), "{path:?}");
        assert!(!path.to_string_lossy().contains(".."), "{path:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_saved_long_path_becomes_plain() {
        let mut path = PathBuf::from(r"\\?\C:\Notes\a.md");
        make_plain(&mut path);
        assert_eq!(path.as_os_str(), r"C:\Notes\a.md");
        // A name only the long form can hold stays.
        let mut path = PathBuf::from(r"\\?\C:\Notes\nul.md.");
        make_plain(&mut path);
        assert_eq!(path.as_os_str(), r"\\?\C:\Notes\nul.md.");
    }
}
