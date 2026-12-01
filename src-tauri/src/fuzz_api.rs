//! Entry points for the fuzz targets in `src-tauri/fuzz/` (CCS-1409).
//!
//! Each function takes raw fuzzer bytes, feeds them to one parser that sees
//! untrusted input and checks the invariants that must hold for any input.
//! A panic is a finding. Compiled with the `fuzzing` feature (the fuzz
//! crate) and in tests, where `tests::corpus_and_regressions_replay`
//! replays the seed corpus and every minimized crash in
//! `fuzz/regressions/<target>/`.

/// Anthropic Messages SSE body → aggregated message (stream aggregator).
pub fn anthropic_sse(data: &[u8]) {
    let body = String::from_utf8_lossy(data);
    if let Ok(message) = crate::proxy::codec::anthropic_sse::collect_message(&body) {
        // Whatever was aggregated replays as events that aggregate again.
        let replay: String = crate::proxy::codec::anthropic_sse::message_to_events(&message)
            .iter()
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .collect();
        crate::proxy::codec::anthropic_sse::collect_message(&replay)
            .expect("a replayed message aggregates");
    }
}

/// `ccswitch://` deep link → import request.
pub fn deep_link(data: &[u8]) {
    if let Ok(url) = std::str::from_utf8(data) {
        let _ = crate::deeplink::parse_deeplink_url(url);
    }
}

/// Team bundle file and payload, and preset-pack archives (zip).
pub fn bundle_decode(data: &[u8]) {
    if let Ok(signed) =
        serde_json::from_slice::<crate::services::team_bundle::SignedTeamBundle>(data)
    {
        let _ = crate::services::team_bundle::verify(&signed);
    }
    if let Ok(bundle) = serde_json::from_slice::<crate::services::team_bundle::TeamBundle>(data) {
        // A decoded bundle serializes back to something that decodes.
        let text = serde_json::to_string(&bundle).expect("bundle serializes");
        serde_json::from_str::<crate::services::team_bundle::TeamBundle>(&text)
            .expect("bundle round-trips");
    }
    let _ = crate::packs::verify(data, &[]);
}

/// Codex config.toml + common-config snippet, split at the first NUL byte:
/// merging and removing the snippet never fails on valid TOML and always
/// yields valid TOML.
pub fn codex_toml_merge(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (config, snippet) = text.split_once('\0').unwrap_or((text, ""));
    let valid = |s: &str| s.trim().is_empty() || s.parse::<toml_edit::DocumentMut>().is_ok();
    if !valid(config) || !valid(snippet) {
        return;
    }
    use crate::services::provider::update_toml_common_config_snippet as update;
    let merged = update(config, snippet, true).expect("merging valid TOML succeeds");
    assert!(valid(&merged), "merge produced invalid TOML:\n{merged}");
    let removed = update(&merged, snippet, false).expect("removing valid TOML succeeds");
    assert!(valid(&removed), "removal produced invalid TOML:\n{removed}");
}

/// A fuzz entry point.
pub type Target = fn(&[u8]);

/// Name → entry point, for the replay test.
pub const TARGETS: &[(&str, Target)] = &[
    ("anthropic_sse", anthropic_sse),
    ("deep_link", deep_link),
    ("bundle_decode", bundle_decode),
    ("codex_toml_merge", codex_toml_merge),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// Seed corpus and minimized crashes run on every `cargo test`, so a
    /// fixed crash stays fixed.
    #[test]
    fn corpus_and_regressions_replay() {
        let fuzz = Path::new(env!("CARGO_MANIFEST_DIR")).join("fuzz");
        let mut replayed = 0;
        for (name, target) in TARGETS {
            for dir in ["corpus", "regressions"] {
                let Ok(entries) = std::fs::read_dir(fuzz.join(dir).join(name)) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.file_name().is_some_and(|n| n == ".gitkeep") {
                        continue;
                    }
                    let data = std::fs::read(&path).unwrap();
                    let result = std::panic::catch_unwind(|| target(&data));
                    assert!(result.is_ok(), "{name} panics on {}", path.display());
                    replayed += 1;
                }
            }
        }
        assert!(replayed >= TARGETS.len(), "every target has a seed input");
    }

    #[test]
    fn targets_reject_garbage_without_panicking() {
        for (_, target) in TARGETS {
            for input in [&b""[..], b"\0", b"\xff\xfe", b"data: {\n\n", b"[a\0[b"] {
                target(input);
            }
        }
    }
}
