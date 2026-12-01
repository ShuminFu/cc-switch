//! REF-23: no non-test Rust file in the crate may grow past [`MAX_LINES`].
//!
//! `src/proxy` has its own, stricter guard (`proxy::file_size_guard`, REF-20)
//! and is skipped here. Test files (`tests.rs`, `*_tests.rs`, anything under a
//! `tests/` directory) are exempt. Split a growing file by topic, or move its
//! inline tests to `<module>/tests.rs`, instead of adding an exception.

const MAX_LINES: usize = 1500;

fn is_test_file(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    name == "tests.rs"
        || name.ends_with("_tests.rs")
        || rel.starts_with("tests/")
        || rel.contains("/tests/")
}

#[test]
fn crate_files_stay_under_the_line_limit() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack = vec![root.clone()];
    let mut offenders = Vec::new();
    let mut scanned = 0;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read dir") {
            let path = entry.expect("dir entry").path();
            let rel = path
                .strip_prefix(&root)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                if rel != "proxy" {
                    stack.push(path);
                }
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") || is_test_file(&rel) {
                continue;
            }
            scanned += 1;
            let lines = std::fs::read_to_string(&path)
                .expect("read source")
                .lines()
                .count();
            if lines > MAX_LINES {
                offenders.push(format!("{rel}: {lines} lines (limit {MAX_LINES})"));
            }
        }
    }
    assert!(scanned > 200, "scanned only {scanned} files");
    assert!(
        offenders.is_empty(),
        "split these files (REF-23):\n{}",
        offenders.join("\n")
    );
}

#[test]
fn test_file_detection() {
    assert!(is_test_file("services/skill/tests.rs"));
    assert!(is_test_file("database/backup/restore_staging_tests.rs"));
    assert!(is_test_file("services/proxy/tests/codex.rs"));
    assert!(!is_test_file("services/skill.rs"));
    assert!(!is_test_file("services/contests.rs"));
}
