//! PL-10: keep the previous version and roll back to it.

use std::collections::BTreeMap;

use super::*;

/// Relative path → contents of every file under `root` (symlinks as "-> target").
fn tree(root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(p) = stack.pop() {
        let meta = std::fs::symlink_metadata(&p).unwrap();
        let rel = p
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if meta.file_type().is_symlink() {
            out.insert(
                rel,
                format!("-> {}", std::fs::read_link(&p).unwrap().display()),
            );
        } else if meta.is_dir() {
            for e in std::fs::read_dir(&p).unwrap() {
                stack.push(e.unwrap().path());
            }
        } else {
            out.insert(rel, std::fs::read_to_string(&p).unwrap());
        }
    }
    out
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn fake_bundle(root: &Path) -> PathBuf {
    let app = root.join("CC Switch.app");
    write(&app.join("Contents/MacOS/cc-switch"), "binary v1");
    write(&app.join("Contents/Info.plist"), "<plist>1.0</plist>");
    #[cfg(unix)]
    {
        std::fs::create_dir_all(app.join("Contents/Frameworks/A.framework/Versions/A")).unwrap();
        write(
            &app.join("Contents/Frameworks/A.framework/Versions/A/A"),
            "fw",
        );
        std::os::unix::fs::symlink(
            "Versions/A/A",
            app.join("Contents/Frameworks/A.framework/A"),
        )
        .unwrap();
    }
    app
}

/// Simulate the updater replacing the installation.
fn install_v2(app: &Path) {
    write(&app.join("Contents/MacOS/cc-switch"), "binary v2");
    write(&app.join("Contents/Resources/new-in-v2.txt"), "new");
}

#[cfg(unix)]
#[test]
fn rollback_restores_the_previous_bundle_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let app = fake_bundle(dir.path());
    let before = tree(&app);
    let root = dir.path().join("data/rollback");
    let target = InstallTarget {
        kind: InstallKind::MacApp,
        path: app.clone(),
    };
    snapshot(&target, &root, "3.17.0", 24).unwrap();
    install_v2(&app);
    assert_ne!(tree(&app), before);

    let info = info(&root, 24).unwrap();
    assert_eq!((info.version.as_str(), info.compatible), ("3.17.0", true));

    let restored = restore(&root, 24).unwrap();
    assert_eq!(restored.version, "3.17.0");
    assert_eq!(
        tree(&app),
        before,
        "the old binary, resources and symlinks are back"
    );
    assert!(!old_name(&app).exists(), "no leftovers");
    assert!(load_manifest(&root).is_none(), "the backup is consumed");
}

#[test]
fn rollback_refuses_a_database_the_old_version_cannot_read() {
    let dir = tempfile::tempdir().unwrap();
    let app = fake_bundle(dir.path());
    let root = dir.path().join("rollback");
    let target = InstallTarget {
        kind: InstallKind::MacApp,
        path: app.clone(),
    };
    snapshot(&target, &root, "3.17.0", 23).unwrap();
    install_v2(&app);
    let after_update = tree(&app);

    assert!(!info(&root, 24).unwrap().compatible);
    let err = restore(&root, 24).unwrap_err();
    assert_eq!(err.code(), "update.rollback_schema_newer");
    assert_eq!(tree(&app), after_update, "nothing was touched");
    assert!(load_manifest(&root).is_some(), "the backup is kept");
}

#[test]
fn windows_overlay_restores_the_install_folder() {
    let dir = tempfile::tempdir().unwrap();
    let install = dir.path().join("CC Switch");
    write(&install.join("cc-switch.exe"), "exe v1");
    write(&install.join("resources/a.json"), "a1");
    let before = tree(&install);
    let root = dir.path().join("rollback");
    let target = InstallTarget {
        kind: InstallKind::WindowsDir,
        path: install.clone(),
    };
    snapshot(&target, &root, "3.17.0", 24).unwrap();
    write(&install.join("cc-switch.exe"), "exe v2");
    write(&install.join("resources/a.json"), "a2");
    write(&install.join("uninstall-v2.exe"), "u");

    restore(&root, 24).unwrap();
    // Leftovers that could not be deleted (running exe) are cleaned later.
    cleanup_leftovers(&target);
    assert_eq!(tree(&install), before);
}

#[test]
fn only_one_previous_version_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("CC_Switch.AppImage");
    write(&file, "v1");
    let root = dir.path().join("rollback");
    let target = InstallTarget {
        kind: InstallKind::AppImage,
        path: file.clone(),
    };
    snapshot(&target, &root, "1.0.0", 22).unwrap();
    write(&file, "v2");
    snapshot(&target, &root, "2.0.0", 23).unwrap();
    write(&file, "v3");
    assert_eq!(std::fs::read_dir(root.join(BACKUP_DIR)).unwrap().count(), 1);
    assert_eq!(load_manifest(&root).unwrap().version, "2.0.0");
    restore(&root, 23).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "v2");
}

#[test]
fn nothing_to_roll_back_without_a_backup() {
    let dir = tempfile::tempdir().unwrap();
    assert!(info(dir.path(), 24).is_none());
    assert_eq!(
        restore(dir.path(), 24).unwrap_err().code(),
        "update.rollback_unavailable"
    );
}
