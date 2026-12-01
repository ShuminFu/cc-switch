//! REF-20: no file under `src/proxy` may grow past [`MAX_LINES`].
//!
//! Split a growing file by topic (child modules with `impl` blocks of the
//! parent's types), or move its inline tests to `<module>/tests.rs` and
//! `<module>/tests/<topic>.rs`. There are no exceptions.

const MAX_LINES: usize = 800;

#[test]
fn proxy_files_stay_under_the_line_limit() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/proxy");
    let mut stack = vec![root.clone()];
    let mut offenders = Vec::new();
    let mut scanned = 0;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            scanned += 1;
            let rel = path
                .strip_prefix(&root)
                .expect("under src/proxy")
                .to_string_lossy()
                .replace('\\', "/");
            let lines = std::fs::read_to_string(&path)
                .expect("read source")
                .lines()
                .count();
            if lines > MAX_LINES {
                offenders.push(format!("{rel}: {lines} lines (limit {MAX_LINES})"));
            }
        }
    }
    assert!(scanned > 50, "scanned only {scanned} files");
    assert!(
        offenders.is_empty(),
        "split these files (REF-20):\n{}",
        offenders.join("\n")
    );
}
