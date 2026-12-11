//! Exercise discovery and installation against an isolated per-user registry.
#[cfg(unix)]
#[test]
fn installs_a_versioned_executable_without_changing_the_source() {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("example");
    fs::write(&source, "#!/bin/sh\ncat >/dev/null\necho '{\"api\":1,\"id\":\"example\",\"tab\":\"Example\",\"commands\":[]}'\n").unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).unwrap();
    let registry = scratch.path().join("installed");
    let viewer = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_md-viewer"));
        cmd.env("MD_VIEWER_PLUGIN_DIR", &registry);
        cmd
    };
    let empty = viewer().arg("--list-plugins").output().unwrap();
    assert!(empty.status.success() && empty.stdout.is_empty());
    let installed = viewer()
        .arg("--install-plugin")
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        installed.status.success(),
        "{}",
        String::from_utf8_lossy(&installed.stderr)
    );
    assert!(source.is_file());
    let list = viewer().arg("--list-plugins").output().unwrap();
    assert_eq!(
        String::from_utf8(list.stdout).unwrap().trim(),
        "example\tExample"
    );
    fs::write(&source, "#!/bin/sh\ncat >/dev/null\necho '{\"api\":99,\"id\":\"future\",\"tab\":\"Future\",\"commands\":[]}'\n").unwrap();
    assert!(!viewer()
        .arg("--install-plugin")
        .arg(&source)
        .output()
        .unwrap()
        .status
        .success());
    assert!(!registry.join("future").exists());
}
