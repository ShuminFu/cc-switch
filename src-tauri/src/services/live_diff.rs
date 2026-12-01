//! Redacted unified diffs of live config files (LIVE-F1 / LIVE-F2 / LIVE-F3).
//!
//! Every line is redacted *before* diffing, so secrets never reach the UI. A
//! redacted value keeps a 4-hex fingerprint of its hash, which shows that a key
//! changed without revealing anything usable.

use std::sync::OnceLock;

use regex::{Captures, Regex};
use serde::Serialize;

/// Diff of one file
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LiveFileDiff {
    pub path: String,
    /// "created" | "modified" | "deleted" | "unchanged"
    pub status: String,
    /// Unified diff of the redacted texts (empty when unchanged)
    pub diff: String,
    pub added: u32,
    pub removed: u32,
    /// The diff was cut to keep the payload small
    pub truncated: bool,
}

const MASK: &str = "••••";
const MAX_DIFF_BYTES: usize = 200 * 1024;
const MAX_LCS_CELLS: usize = 4_000_000;

fn secret_key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)^(\s*(?:-\s*)?(?:export\s+)?["']?)([A-Za-z0-9_.\-]*(?:key|token|secret|password|passwd|credential|auth|bearer|cookie)[A-Za-z0-9_.\-]*)(["']?\s*[:=]\s*)(.*)$"#,
        )
        .expect("valid regex")
    })
}

fn inline_secret_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(concat!(
            r"(?:\bsk-[A-Za-z0-9_\-]{8,}|\bsk_[A-Za-z0-9]{8,}|\bgh[pousr]_[A-Za-z0-9]{8,}",
            r"|\bxox[abpr]-[A-Za-z0-9\-]{8,}|\bAIza[0-9A-Za-z_\-]{20,}",
            r"|\beyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{5,})"
        ))
        .expect("valid regex")
    })
}

fn bearer_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=\-]{6,}").unwrap())
}

fn url_cred_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"://[^/@\s:]+:[^/@\s]+@").unwrap())
}

fn query_secret_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)([?&](?:key|api_key|apikey|token|access_token|secret)=)[^&\s\x22']+")
            .unwrap()
    })
}

fn fingerprint(value: &str) -> String {
    let hash = crate::live_write::sha256_hex(value.as_bytes());
    format!("{MASK}#{}", &hash[..4])
}

/// Masks the value part of `key = value` / `"key": "value"` / `key: value`
fn mask_value(raw: &str) -> String {
    let trimmed = raw.trim_end();
    let (body, trailing) = match trimmed.strip_suffix(',') {
        Some(b) => (b.trim_end(), ","),
        None => (trimmed, ""),
    };
    let unquoted = body.trim_matches(|c| c == '"' || c == '\'');
    // Structural or non-secret scalar values stay readable
    if body.is_empty()
        || body.starts_with('{')
        || body.starts_with('[')
        || matches!(unquoted, "true" | "false" | "null" | "~" | "")
        || unquoted.parse::<f64>().is_ok()
    {
        return raw.to_string();
    }
    let quote = if body.starts_with('"') {
        "\""
    } else if body.starts_with('\'') {
        "'"
    } else {
        ""
    };
    format!("{quote}{}{quote}{trailing}", fingerprint(unquoted))
}

/// Redacts one line of a config file
pub fn redact_line(line: &str) -> String {
    let line = if let Some(caps) = secret_key_re().captures(line) {
        format!(
            "{}{}{}{}",
            &caps[1],
            &caps[2],
            &caps[3],
            mask_value(&caps[4])
        )
    } else {
        line.to_string()
    };
    let line = inline_secret_re()
        .replace_all(&line, |c: &Captures| fingerprint(&c[0]))
        .into_owned();
    let line = bearer_re()
        .replace_all(&line, |c: &Captures| format!("{} {MASK}", &c[1]))
        .into_owned();
    let line = url_cred_re()
        .replace_all(&line, format!("://{MASK}@").as_str())
        .into_owned();
    query_secret_re()
        .replace_all(&line, |c: &Captures| format!("{}{MASK}", &c[1]))
        .into_owned()
}

/// Redacts a whole text, line by line
pub fn redact_text(text: &str) -> String {
    text.lines().map(redact_line).collect::<Vec<_>>().join("\n")
}

fn decode(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Equal,
    Delete,
    Insert,
}

/// Line edit script: (op, old index, new index)
fn edit_script(old: &[String], new: &[String]) -> Vec<(Op, usize, usize)> {
    let mut prefix = 0;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old.len() - prefix
        && suffix < new.len() - prefix
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let a = &old[prefix..old.len() - suffix];
    let b = &new[prefix..new.len() - suffix];
    let mut ops: Vec<(Op, usize, usize)> = (0..prefix).map(|i| (Op::Equal, i, i)).collect();

    if a.len().saturating_mul(b.len()) <= MAX_LCS_CELLS {
        // LCS table over the changed middle
        let (n, m) = (a.len(), b.len());
        let mut dp = vec![0u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                dp[i * (m + 1) + j] = if a[i] == b[j] {
                    dp[(i + 1) * (m + 1) + j + 1] + 1
                } else {
                    dp[(i + 1) * (m + 1) + j].max(dp[i * (m + 1) + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && a[i] == b[j] {
                ops.push((Op::Equal, prefix + i, prefix + j));
                i += 1;
                j += 1;
            } else if j < m && (i == n || dp[i * (m + 1) + j + 1] >= dp[(i + 1) * (m + 1) + j]) {
                ops.push((Op::Insert, prefix + i, prefix + j));
                j += 1;
            } else {
                ops.push((Op::Delete, prefix + i, prefix + j));
                i += 1;
            }
        }
    } else {
        ops.extend((0..a.len()).map(|i| (Op::Delete, prefix + i, prefix)));
        ops.extend((0..b.len()).map(|j| (Op::Insert, prefix + a.len(), prefix + j)));
    }

    let (old_base, new_base) = (old.len() - suffix, new.len() - suffix);
    ops.extend((0..suffix).map(|k| (Op::Equal, old_base + k, new_base + k)));
    ops
}

/// Unified diff (3 lines of context) of two texts
pub fn unified_diff(old: &str, new: &str) -> (String, u32, u32) {
    const CONTEXT: usize = 3;
    let old_lines: Vec<String> = old.lines().map(str::to_string).collect();
    let new_lines: Vec<String> = new.lines().map(str::to_string).collect();
    let ops = edit_script(&old_lines, &new_lines);
    let changed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, (op, _, _))| *op != Op::Equal)
        .map(|(i, _)| i)
        .collect();
    let added = ops.iter().filter(|(op, _, _)| *op == Op::Insert).count() as u32;
    let removed = ops.iter().filter(|(op, _, _)| *op == Op::Delete).count() as u32;
    if changed.is_empty() {
        return (String::new(), 0, 0);
    }

    // Group changes into hunks
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for &idx in &changed {
        let start = idx.saturating_sub(CONTEXT);
        let end = (idx + CONTEXT + 1).min(ops.len());
        match hunks.last_mut() {
            Some(last) if start <= last.1 => last.1 = end,
            _ => hunks.push((start, end)),
        }
    }

    let mut out = String::new();
    for (start, end) in hunks {
        let slice = &ops[start..end];
        let old_start = slice[0].1;
        let new_start = slice[0].2;
        let old_count = slice.iter().filter(|(op, _, _)| *op != Op::Insert).count();
        let new_count = slice.iter().filter(|(op, _, _)| *op != Op::Delete).count();
        out.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            if old_count == 0 {
                old_start
            } else {
                old_start + 1
            },
            old_count,
            if new_count == 0 {
                new_start
            } else {
                new_start + 1
            },
            new_count
        ));
        for (op, i, j) in slice {
            match op {
                Op::Equal => {
                    out.push(' ');
                    out.push_str(&old_lines[*i]);
                }
                Op::Delete => {
                    out.push('-');
                    out.push_str(&old_lines[*i]);
                }
                Op::Insert => {
                    out.push('+');
                    out.push_str(&new_lines[*j]);
                }
            }
            out.push('\n');
        }
    }
    (out, added, removed)
}

/// Redacted diff between an old and a new version of a file
pub fn diff_file(path: &std::path::Path, old: Option<&[u8]>, new: Option<&[u8]>) -> LiveFileDiff {
    let status = match (old, new) {
        (None, Some(_)) => "created",
        (Some(_), None) => "deleted",
        (Some(a), Some(b)) if a == b => "unchanged",
        (None, None) => "unchanged",
        _ => "modified",
    };
    let old_text = old.map(|b| redact_text(&decode(b))).unwrap_or_default();
    let new_text = new.map(|b| redact_text(&decode(b))).unwrap_or_default();
    let (mut diff, added, removed) = if status == "unchanged" {
        (String::new(), 0, 0)
    } else {
        unified_diff(&old_text, &new_text)
    };
    let mut truncated = false;
    if diff.len() > MAX_DIFF_BYTES {
        let mut cut = MAX_DIFF_BYTES;
        while !diff.is_char_boundary(cut) {
            cut -= 1;
        }
        diff.truncate(cut);
        truncated = true;
    }
    LiveFileDiff {
        path: path.display().to_string(),
        status: status.to_string(),
        diff,
        added,
        removed,
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn redacts_common_secret_shapes() {
        let cases = [
            r#"    "ANTHROPIC_AUTH_TOKEN": "sk-ant-abcdefghijklmnop","#,
            r#"experimental_bearer_token = "abcdef123456""#,
            "GEMINI_API_KEY=AIzaSyA-very-secret-value-123",
            "  api_key: plain-secret-value",
            r#""Authorization": "Bearer abcdefghijk""#,
            r#"base_url = "https://user:pass@example.com/v1""#,
            r#"url = "https://x.test/v1?key=secretvalue&y=1""#,
            r#"note = "uses sk-abcdefghijklmnopqrstu inline""#,
        ];
        for line in cases {
            let out = redact_line(line);
            for secret in [
                "sk-ant-abcdefghijklmnop",
                "abcdef123456",
                "very-secret",
                "plain-secret-value",
                "abcdefghijk",
                "pass@",
                "secretvalue",
                "sk-abcdefghijklmnopqrstu",
            ] {
                assert!(!out.contains(secret), "{line} -> {out}");
            }
            assert!(out.contains(MASK), "{line} -> {out}");
        }
    }

    #[test]
    fn keeps_non_secret_values_readable() {
        assert_eq!(
            redact_line("requires_openai_auth = true"),
            "requires_openai_auth = true"
        );
        assert_eq!(
            redact_line(r#""ANTHROPIC_BASE_URL": "https://api.example.com","#),
            r#""ANTHROPIC_BASE_URL": "https://api.example.com","#
        );
        assert_eq!(redact_line(r#""env": {"#), r#""env": {"#);
    }

    #[test]
    fn changed_secret_shows_up_as_changed_line_without_values() {
        let old = br#"{
  "env": {
    "ANTHROPIC_AUTH_TOKEN": "sk-old-0000000000",
    "ANTHROPIC_BASE_URL": "https://a.example"
  }
}"#;
        let new = br#"{
  "env": {
    "ANTHROPIC_AUTH_TOKEN": "sk-new-1111111111",
    "ANTHROPIC_BASE_URL": "https://b.example"
  }
}"#;
        let d = diff_file(Path::new("/x/settings.json"), Some(old), Some(new));
        assert_eq!(d.status, "modified");
        assert_eq!((d.added, d.removed), (2, 2));
        assert!(!d.diff.contains("sk-old") && !d.diff.contains("sk-new"));
        assert!(d
            .diff
            .contains("+    \"ANTHROPIC_BASE_URL\": \"https://b.example\""));
        assert!(d.diff.starts_with("@@ -1,6 +1,6 @@"));
    }

    #[test]
    fn created_and_unchanged_files() {
        let d = diff_file(Path::new("/x/a.toml"), None, Some(b"a = 1\n"));
        assert_eq!(d.status, "created");
        assert_eq!(d.diff, "@@ -0,0 +1,1 @@\n+a = 1\n");
        let d = diff_file(Path::new("/x/a.toml"), Some(b"a"), Some(b"a"));
        assert_eq!(d.status, "unchanged");
        assert!(d.diff.is_empty());
    }
}
