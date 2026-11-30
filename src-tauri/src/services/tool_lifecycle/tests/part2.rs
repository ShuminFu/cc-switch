//! Second half of the tool_lifecycle tests (CCS-607).

use super::*;

#[test]
fn opencode_extra_search_paths_includes_install_and_fallback_dirs() {
    let home = PathBuf::from("/home/tester");
    let install_dir = Some(std::ffi::OsString::from("/custom/opencode/bin"));
    let xdg_bin_dir = Some(std::ffi::OsString::from("/xdg/bin"));
    let gopath =
        std::env::join_paths([PathBuf::from("/go/path1"), PathBuf::from("/go/path2")]).ok();

    let paths = opencode_extra_search_paths(&home, install_dir, xdg_bin_dir, gopath);

    assert_eq!(paths[0], PathBuf::from("/custom/opencode/bin"));
    assert_eq!(paths[1], PathBuf::from("/xdg/bin"));
    assert!(paths.contains(&PathBuf::from("/home/tester/bin")));
    assert!(paths.contains(&PathBuf::from("/home/tester/.opencode/bin")));
    assert!(paths.contains(&PathBuf::from("/home/tester/.bun/bin")));
    assert!(paths.contains(&PathBuf::from("/home/tester/go/bin")));
    assert!(paths.contains(&PathBuf::from("/go/path1/bin")));
    assert!(paths.contains(&PathBuf::from("/go/path2/bin")));
}

#[test]
fn opencode_extra_search_paths_deduplicates_repeated_entries() {
    let home = PathBuf::from("/home/tester");
    let same_dir = Some(std::ffi::OsString::from("/same/path"));

    let paths = opencode_extra_search_paths(&home, same_dir.clone(), same_dir, None);

    let count = paths
        .iter()
        .filter(|path| path.as_path() == Path::new("/same/path"))
        .count();
    assert_eq!(count, 1);
}

#[test]
fn opencode_extra_search_paths_deduplicates_bun_default_dir() {
    let home = PathBuf::from("/home/tester");
    let paths = opencode_extra_search_paths(&home, None, None, None);

    let count = paths
        .iter()
        .filter(|path| path.as_path() == Path::new("/home/tester/.bun/bin"))
        .count();
    assert_eq!(count, 1);
}

#[test]
fn cli_path_env_search_paths_include_path_entries_and_dedupe() {
    let temp = tempfile::tempdir().expect("temp dir should be created");
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    std::fs::create_dir_all(&first).expect("first dir should be created");
    std::fs::create_dir_all(&second).expect("second dir should be created");

    let path_env = std::env::join_paths([first.clone(), second.clone(), first.clone()])
        .expect("test path env should be joinable");
    let mut paths = vec![first.clone()];

    extend_from_cli_path_env(&mut paths, Some(path_env));

    assert!(paths.contains(&second));
    assert_eq!(paths.iter().filter(|path| *path == &first).count(), 1);
}

#[test]
fn child_search_paths_include_existing_children_with_suffix() {
    let temp = tempfile::tempdir().expect("temp dir should be created");
    let base = temp.path().join("node");
    let bin = base.join("25.8.0").join("bin");
    std::fs::create_dir_all(&bin).expect("version bin should be created");

    let mut paths = Vec::new();
    extend_existing_child_search_paths(&mut paths, &base, Some("bin"));

    assert!(paths.contains(&bin));
}

#[test]
fn env_child_dir_appends_child_and_dedupes() {
    let base = std::ffi::OsString::from("/custom/toolchain");
    let mut paths = Vec::new();

    push_env_child_dir(&mut paths, Some(base.clone()), "bin");
    push_env_child_dir(&mut paths, Some(base), "bin");

    assert_eq!(paths, vec![PathBuf::from("/custom/toolchain").join("bin")]);
}

#[cfg(target_os = "windows")]
#[test]
fn cli_path_env_skips_windows_apps_alias_dir() {
    assert!(is_windows_app_execution_alias_dir(Path::new(
        r"C:\Users\tester\AppData\Local\Microsoft\WindowsApps"
    )));
    assert!(!is_windows_app_execution_alias_dir(Path::new(
        r"C:\Users\tester\AppData\Roaming\npm"
    )));
}

#[test]
fn mise_node_search_paths_include_shims_and_installed_node_bins() {
    let temp = tempfile::tempdir().expect("temp dir should be created");
    let home = temp.path();
    let node_bin = home
        .join(".local/share/mise/installs/node/25.8.0")
        .join("bin");
    std::fs::create_dir_all(&node_bin).expect("node bin should be created");

    let mut paths = Vec::new();
    extend_mise_node_search_paths(&mut paths, home);

    assert!(paths.contains(&home.join(".local/share/mise/shims")));
    assert!(paths.contains(&node_bin));
}

#[cfg(not(target_os = "windows"))]
#[test]
fn tool_executable_candidates_non_windows_uses_plain_binary_name() {
    let dir = PathBuf::from("/usr/local/bin");
    let candidates = tool_executable_candidates("opencode", &dir);

    assert_eq!(candidates, vec![PathBuf::from("/usr/local/bin/opencode")]);
}

#[cfg(target_os = "windows")]
#[test]
fn tool_executable_candidates_windows_includes_cmd_exe_and_plain_name() {
    let dir = PathBuf::from("C:\\tools");
    let candidates = tool_executable_candidates("opencode", &dir);

    assert_eq!(
        candidates,
        vec![
            PathBuf::from("C:\\tools\\opencode.cmd"),
            PathBuf::from("C:\\tools\\opencode.exe"),
            PathBuf::from("C:\\tools\\opencode"),
        ]
    );
}

#[cfg(target_os = "windows")]
#[test]
fn tool_executable_candidates_windows_skips_shadowed_npm_unix_shim() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let extensionless = dir.path().join("codex");
    let cmd = dir.path().join("codex.cmd");
    std::fs::write(&extensionless, "").expect("extensionless shim should be created");
    std::fs::write(&cmd, "").expect("cmd shim should be created");

    let candidates = tool_executable_candidates("codex", dir.path());

    assert_eq!(candidates, vec![cmd.clone(), dir.path().join("codex.exe")]);
    assert!(!candidates.contains(&extensionless));
}

#[cfg(target_os = "windows")]
#[test]
fn windows_runnable_sibling_prefers_cmd_over_extensionless_tool() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let extensionless = dir.path().join("codex");
    let cmd = dir.path().join("codex.cmd");
    std::fs::write(&extensionless, "").expect("extensionless shim should be created");
    std::fs::write(&cmd, "").expect("cmd shim should be created");

    let preferred = windows_runnable_sibling_for_extensionless_tool(&extensionless);

    assert_eq!(preferred.as_deref(), Some(cmd.as_path()));
}
