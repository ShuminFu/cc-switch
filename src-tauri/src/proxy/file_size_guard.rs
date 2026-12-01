//! REF-20: no file under `src/proxy` may grow past [`MAX_LINES`].
//!
//! The files listed in [`OVERSIZED`] predate the rule; each may only shrink
//! (lower its entry when it does, and drop it once it is under the limit).
//! Split a growing file by topic, or move its inline tests to
//! `<module>/tests.rs`, instead of raising a number here.

const MAX_LINES: usize = 800;

/// `(path under src/proxy, current line count)`: the ratchet.
const OVERSIZED: &[(&str, usize)] = &[
    ("copilot_optimizer.rs", 1539),
    ("forwarder/tests.rs", 1302),
    ("providers/bridge/anthropic.rs", 1272),
    ("providers/bridge/legacy_streams/responses.rs", 1555),
    ("providers/bridge/openai_chat.rs", 1084),
    ("providers/bridge/openai_responses.rs", 1099),
    ("providers/claude.rs", 2577),
    ("providers/codex_oauth_auth.rs", 1082),
    ("providers/copilot_auth.rs", 2039),
    ("providers/streaming_codex_anthropic.rs", 1060),
    ("providers/streaming_codex_chat.rs", 1040),
    ("providers/streaming_gemini.rs", 1021),
    ("providers/streaming_responses.rs", 2007),
    ("providers/transform.rs", 1331),
    ("providers/transform_codex_anthropic.rs", 1681),
    ("providers/transform_codex_chat.rs", 2361),
    ("providers/transform_gemini.rs", 1509),
    ("providers/transform_responses.rs", 1628),
    ("response_processor.rs", 1268),
];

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
            let limit = OVERSIZED
                .iter()
                .find(|(file, _)| *file == rel)
                .map_or(MAX_LINES, |(_, n)| *n);
            if lines > limit {
                offenders.push(format!("{rel}: {lines} lines (limit {limit})"));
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
