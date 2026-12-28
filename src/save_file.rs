// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing a document's file so that a failure costs nothing (devlog 299).

use std::{
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

/// Where the new text is written before it takes the place of `path`: in the
/// same folder, since a rename works only within one drive.
pub(crate) fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".mdv-tmp-{}", std::process::id()));
    name.into()
}

/// Put `text` in the place of the file at `path`, with the file's
/// permissions. It is written beside the file and renamed over it: the file
/// holds the old text or the new one, never a part, and after a failure
/// nothing else is left in the folder. A read-only file is refused.
pub(crate) fn replace_file(path: &Path, text: &str) -> io::Result<()> {
    // Through a symbolic link, or the rename would put a file in its place.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let permissions = fs::metadata(&path).ok().map(|found| found.permissions());
    if permissions.as_ref().is_some_and(|it| refuses(&path, it)) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the file is read-only",
        ));
    }
    let temp = temp_path(&path);
    let written = write_new(&temp, text, permissions).and_then(|()| fs::rename(&temp, &path));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

/// Whether the file at `path` may not be written. The rename does not care:
/// it only needs the folder's permission.
fn refuses(path: &Path, permissions: &fs::Permissions) -> bool {
    permissions.readonly()
        // Someone else's file, or a list of rights beyond the plain ones.
        || fs::OpenOptions::new()
            .write(true)
            .open(path)
            .is_err_and(|error| error.kind() == io::ErrorKind::PermissionDenied)
}

/// Write `text` to `temp` with `permissions`. Nobody may read it there who
/// may not read the file itself, so it has them before it has the text.
fn write_new(temp: &Path, text: &str, permissions: Option<fs::Permissions>) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if let Some(permissions) = &permissions {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        options.mode(permissions.mode());
    }
    options.open(temp)?.write_all(text.as_bytes())?;
    if let Some(permissions) = permissions {
        // Those the umask took away. A drive without permissions refuses.
        let _ = fs::set_permissions(temp, permissions);
    }
    Ok(())
}
