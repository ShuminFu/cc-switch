//! QA-05: the reference docs, `dispatch` and the CLI cannot drift from
//! [`super::spec`]. Regenerate the docs with
//! `CC_SWITCH_UPDATE_REFERENCE=1 cargo test reference`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::spec::{self, Ty, EVENTS, METHODS};

pub(crate) const BEGIN: &str = "<!-- BEGIN GENERATED (do not edit; see";
pub(crate) const END: &str = "<!-- END GENERATED -->";

pub(crate) fn repo_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(rel)
}

fn updating() -> bool {
    std::env::var_os("CC_SWITCH_UPDATE_REFERENCE").is_some()
}

/// Compare the generated block of `rel` (between [`BEGIN`] and [`END`])
/// with `generated`, or rewrite it when updating.
pub(crate) fn check_generated_block(rel: &str, generated: &str) {
    let path = repo_path(rel);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{rel}: {e}"));
    let start = text
        .find(BEGIN)
        .unwrap_or_else(|| panic!("{rel}: no generated block"));
    let body = start + text[start..].find('\n').expect("marker line") + 1;
    let end = text[body..]
        .find(END)
        .map(|i| body + i)
        .unwrap_or_else(|| panic!("{rel}: no end marker"));
    let current = &text[body..end];
    if current == generated {
        return;
    }
    if updating() {
        let new = format!("{}{generated}{}", &text[..body], &text[end..]);
        std::fs::write(&path, new).unwrap();
        return;
    }
    panic!(
        "{rel} is out of date with the code; run \
         `CC_SWITCH_UPDATE_REFERENCE=1 cargo test reference` in src-tauri"
    );
}

#[test]
fn reference_docs_match_the_spec() {
    check_generated_block("docs/reference/local-api.md", &spec::render_markdown());

    let schema = format!(
        "{}\n",
        serde_json::to_string_pretty(&spec::json_schema()).unwrap()
    );
    let rel = "docs/reference/local-api.schema.json";
    let path = repo_path(rel);
    let current = std::fs::read_to_string(&path).unwrap_or_default();
    if current != schema {
        assert!(
            updating(),
            "{rel} is out of date; run `CC_SWITCH_UPDATE_REFERENCE=1 cargo test reference`"
        );
        std::fs::write(&path, schema).unwrap();
    }
}

/// Method names in `dispatch`'s match arms (`"a.b" =>`, `"a" | "b" =>`).
fn dispatch_arms() -> BTreeSet<String> {
    let src = std::fs::read_to_string(repo_path("src-tauri/src/local_api/methods.rs")).unwrap();
    let start = src.find("pub async fn dispatch").expect("dispatch");
    let body = &src[start..];
    let end = body
        .find("_ => return Err(MethodError::NotFound)")
        .expect("arm end");
    let mut names = BTreeSet::new();
    for line in body[..end].lines() {
        let line = line.trim();
        let Some((pattern, _)) = line.split_once("=>") else {
            continue;
        };
        if !pattern.starts_with('"') {
            continue;
        }
        for alt in pattern.split('|') {
            names.insert(alt.trim().trim_matches('"').to_string());
        }
    }
    names
}

/// Adding a method to `dispatch` without describing it in the spec (and so
/// in the reference) fails here; so does a spec entry nobody serves.
#[test]
fn dispatch_serves_exactly_the_documented_methods() {
    let served = dispatch_arms();
    let documented: BTreeSet<String> = METHODS.iter().map(|m| m.name.to_string()).collect();
    assert_eq!(
        served, documented,
        "dispatch and local_api::spec::METHODS differ"
    );
}

#[test]
fn spec_entries_are_consistent() {
    let mut seen = BTreeSet::new();
    for m in METHODS {
        assert!(seen.insert(m.name), "duplicate method {}", m.name);
        assert!(
            m.since >= 1 && m.since <= super::PROTOCOL_VERSION,
            "{}",
            m.name
        );
        assert!(!m.summary.is_empty() && !m.result.is_empty(), "{}", m.name);
        let mut params = BTreeSet::new();
        for p in m.params {
            assert!(
                params.insert(p.name),
                "{}: duplicate param {}",
                m.name,
                p.name
            );
            if let Ty::OneOf(values) = p.ty {
                assert!(!values.is_empty());
            }
        }
    }
    let mut events = BTreeSet::new();
    for e in EVENTS {
        assert!(events.insert(e.name), "duplicate event {}", e.name);
    }
    // Every error code a method lists is documented for clients.
    let codes = std::fs::read_to_string(repo_path("docs/dev/error-codes.md")).unwrap();
    for m in METHODS {
        for code in m.errors {
            assert!(
                codes.contains(&format!("`{code}`")),
                "{}: error code {code} is missing from docs/dev/error-codes.md",
                m.name
            );
        }
    }
}

/// EX-05: every method is reachable from a CLI command, and the spec names
/// that command.
#[test]
fn every_method_has_a_cli_command() {
    for m in METHODS {
        let cmd = crate::cli::spec::COMMANDS
            .iter()
            .find(|c| c.methods.contains(&m.name))
            .unwrap_or_else(|| panic!("no CLI command calls {}", m.name));
        assert_eq!(
            m.cli, cmd.usage,
            "{}: spec.cli differs from the CLI",
            m.name
        );
    }
    for c in crate::cli::spec::COMMANDS {
        for name in c.methods {
            assert!(
                spec::method(name).is_some(),
                "{}: unknown method {name}",
                c.usage
            );
        }
    }
}
