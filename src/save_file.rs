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
    replace(path, text, Holds::Whatever).map(|_| ())
}

/// [`replace_file`], unless the file holds anything but `seen` by now: a
/// program may write to it at any time (devlog 300). Returns whether it was
/// replaced.
pub(crate) fn replace_unless_changed(path: &Path, text: &str, seen: &[u8]) -> io::Result<bool> {
    replace(path, text, Holds::Bytes(seen))
}

/// What the file must still hold right before it is replaced.
#[derive(Clone, Copy)]
pub(crate) enum Holds<'a> {
    /// Anything: it is not being written to.
    Whatever,
    /// These bytes, read from it before.
    Bytes(&'a [u8]),
    /// No file at all.
    Nothing,
}

pub(crate) fn replace(path: &Path, text: &str, holds: Holds<'_>) -> io::Result<bool> {
    // Through a symbolic link, or the rename would put a file in its place.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let file = fs::metadata(&path).ok();
    if file.as_ref().is_some_and(|file| refuses(&path, file)) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the file is read-only",
        ));
    }
    let temp = temp_path(&path);
    let written = write_new(&temp, text, file.as_ref()).and_then(|()| {
        // Last thing before the rename.
        let same = match holds {
            Holds::Whatever => true,
            Holds::Bytes(seen) => fs::read(&path)? == seen,
            Holds::Nothing => !path.exists(),
        };
        if same {
            fs::rename(&temp, &path)?;
        }
        Ok(same)
    });
    if !matches!(written, Ok(true)) {
        let _ = fs::remove_file(&temp);
    }
    written
}

/// Whether the file at `path` may not be written. The rename does not care:
/// it only needs the folder's permission.
fn refuses(path: &Path, file: &fs::Metadata) -> bool {
    file.permissions().readonly()
        // Someone else's file, or a list of rights beyond the plain ones.
        || fs::OpenOptions::new()
            .write(true)
            .open(path)
            .is_err_and(|error| error.kind() == io::ErrorKind::PermissionDenied)
}

/// Write `text` to `temp` with the permissions of `file`, which it is to
/// replace. Nobody may read it there who may not read the file itself, so it
/// is its owner's alone until then.
fn write_new(temp: &Path, text: &str, file: Option<&fs::Metadata>) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if file.is_some() {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    options.open(temp)?.write_all(text.as_bytes())?;
    if let Some(file) = file {
        // A drive without permissions refuses.
        let _ = fs::set_permissions(temp, permissions_for(temp, file));
    }
    Ok(())
}

#[cfg(not(unix))]
fn permissions_for(_: &Path, file: &fs::Metadata) -> fs::Permissions {
    file.permissions()
}

/// `file`'s permissions, once `temp` is of its group. If it cannot be, the
/// group it has instead may do no more than everyone may.
#[cfg(unix)]
fn permissions_for(temp: &Path, file: &fs::Metadata) -> fs::Permissions {
    use std::os::unix::fs::{chown, MetadataExt as _, PermissionsExt as _};
    let group = file.gid();
    let mut permissions = file.permissions();
    let has_it = fs::metadata(temp).is_ok_and(|temp| temp.gid() == group);
    if !has_it && chown(temp, None, Some(group)).is_err() {
        let mode = permissions.mode();
        permissions.set_mode(mode & !0o070 | (mode & 0o007) << 3 & mode);
    }
    permissions
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::os::unix::fs::{chown, MetadataExt as _, PermissionsExt as _};

    fn note(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("mdv-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let note = folder.join("note.md");
        fs::write(&note, "old\n").unwrap();
        note
    }

    #[test]
    fn a_file_changed_since_it_was_read_is_left_alone() {
        let note = note("changed");
        assert!(!replace_unless_changed(&note, "mine\n", b"older\n").unwrap());
        assert_eq!(fs::read_to_string(&note).unwrap(), "old\n");
        assert!(!temp_path(&note).exists(), "left behind");
        assert!(replace_unless_changed(&note, "mine\n", b"old\n").unwrap());
        assert_eq!(fs::read_to_string(&note).unwrap(), "mine\n");
        let _ = fs::remove_dir_all(note.parent().unwrap());
    }

    /// More than a new file gets, and less.
    #[test]
    fn a_note_keeps_its_permissions() {
        let note = note("mode");
        for mode in [0o666, 0o600] {
            fs::set_permissions(&note, fs::Permissions::from_mode(mode)).unwrap();
            replace_file(&note, "new\n").unwrap();
            assert_eq!(fs::metadata(&note).unwrap().mode() & 0o777, mode);
        }
        let _ = fs::remove_dir_all(note.parent().unwrap());
    }

    #[test]
    fn a_note_stays_with_its_group() {
        let note = note("group");
        let own = fs::metadata(&note).unwrap().gid();
        let groups = std::process::Command::new("id").arg("-G").output().unwrap();
        let groups = String::from_utf8(groups.stdout).unwrap();
        let mut groups = groups.split_whitespace().map(|id| id.parse().unwrap());
        match groups.find(|&id: &u32| id != own) {
            None => eprintln!("skipped: the user is in one group only"),
            // In a container `id` also lists groups that cannot be given.
            Some(team) if chown(&note, None, Some(team)).is_err() => {
                eprintln!("skipped: no file may have the group {team}");
            }
            Some(team) => {
                fs::set_permissions(&note, fs::Permissions::from_mode(0o640)).unwrap();
                replace_file(&note, "new\n").unwrap();
                let saved = fs::metadata(&note).unwrap();
                assert_eq!((saved.gid(), saved.mode() & 0o777), (team, 0o640));
            }
        }
        let _ = fs::remove_dir_all(note.parent().unwrap());
    }

    /// A file of someone else's is read-only here although its owner may
    /// write to it.
    #[test]
    fn a_file_of_someone_else_is_refused() {
        if fs::metadata("/proc/self").unwrap().uid() == 0 {
            eprintln!("skipped: root may write everything");
            return;
        }
        let theirs = Path::new("/etc/passwd");
        let file = fs::metadata(theirs).unwrap();
        assert!(!file.permissions().readonly());
        assert!(refuses(theirs, &file));
        let own = note("own");
        assert!(!refuses(&own, &fs::metadata(&own).unwrap()));
        let _ = fs::remove_dir_all(own.parent().unwrap());
    }
}
