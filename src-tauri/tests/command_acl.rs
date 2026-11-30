//! PLAT-14: every registered command must be granted by the main window's capability.
//!
//! `build.rs` derives `permissions/app-sets.toml` from `generate_handler!`, and Tauri
//! denies app commands that no capability allows. This test fails when a command is
//! registered but not covered (e.g. the generated file was not refreshed or a set was
//! dropped from `capabilities/default.json`).

use std::collections::BTreeSet;

fn handler_commands() -> BTreeSet<String> {
    let lib = std::fs::read_to_string("src/bootstrap/handlers.rs").unwrap();
    let start = lib.find("generate_handler![").unwrap() + "generate_handler![".len();
    let end = start + lib[start..].find(']').unwrap();
    lib[start..end]
        .lines()
        .map(|l| l.split("//").next().unwrap_or("").trim())
        .flat_map(|l| l.split(','))
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(|e| e.rsplit("::").next().unwrap().replace('_', "-"))
        .collect()
}

#[test]
fn every_registered_command_is_granted_to_the_main_window() {
    let sets: toml::Value =
        toml::from_str(&std::fs::read_to_string("permissions/app-sets.toml").unwrap()).unwrap();
    let capability: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string("capabilities/default.json").unwrap())
            .unwrap();
    let granted_sets: BTreeSet<&str> = capability["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p.as_str())
        .collect();

    let mut allowed = BTreeSet::new();
    for set in sets["set"].as_array().unwrap() {
        if granted_sets.contains(set["identifier"].as_str().unwrap()) {
            for p in set["permissions"].as_array().unwrap() {
                allowed.insert(p.as_str().unwrap().trim_start_matches("allow-").to_string());
            }
        }
    }

    let missing: Vec<_> = handler_commands().difference(&allowed).cloned().collect();
    assert!(
        missing.is_empty(),
        "commands registered in generate_handler! but not granted: {missing:?}"
    );
}

#[test]
fn high_risk_commands_are_kept_out_of_the_regular_set() {
    let sets: toml::Value =
        toml::from_str(&std::fs::read_to_string("permissions/app-sets.toml").unwrap()).unwrap();
    let regular = sets["set"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["identifier"].as_str() == Some("app-commands"))
        .unwrap();
    let regular: Vec<&str> = regular["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p.as_str())
        .collect();
    for risky in ["allow-open-external", "allow-run-tool-lifecycle-action"] {
        assert!(
            !regular.contains(&risky),
            "{risky} must be in app-high-risk"
        );
    }
}
