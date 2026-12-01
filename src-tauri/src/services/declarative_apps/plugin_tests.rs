//! CA-19 (signed catalog plugins) and CA-20 (usage-script templates).

use std::collections::HashSet;
use std::path::Path;

use super::catalog_plugins::{self, install_verified};
use super::plugins::{self, signature_path};
use crate::services::catalog::{self, CatalogPlugin};

const SIGNED: &str = include_str!("fixtures/signed-plugin.json");
const SIGNED_SIG: &str = include_str!("fixtures/signed-plugin.json.sig");
const TEST_PUBKEY: &str = include_str!("fixtures/plugin-test.key.pub");
const SAMPLE_USAGE: &str = include_str!("../../../../docs/plugins/examples/acme-usage.json");

fn entry(version: &str) -> CatalogPlugin {
    CatalogPlugin {
        id: "acme-usage".into(),
        name: "Acme Gateway usage".into(),
        version: version.into(),
        description: None,
        url: "https://plugins.example.com/acme-usage.json".into(),
    }
}

fn reserved() -> HashSet<String> {
    HashSet::new()
}

fn scan(dir: &Path) -> Vec<plugins::LoadedPlugin> {
    plugins::scan_with_key(dir, &reserved(), TEST_PUBKEY)
}

#[test]
fn the_fixture_is_the_sample_plugin() {
    assert_eq!(
        SIGNED, SAMPLE_USAGE,
        "re-sign the fixture after editing the sample"
    );
}

#[test]
fn a_signed_download_is_installed_with_its_signature() {
    let dir = tempfile::tempdir().unwrap();
    let m = install_verified(
        dir.path(),
        &entry("1.0.0"),
        SIGNED.as_bytes(),
        SIGNED_SIG,
        TEST_PUBKEY,
        &reserved(),
    )
    .unwrap();
    assert_eq!(m.id, "acme-usage");
    let file = dir.path().join("acme-usage").join("plugin.json");
    assert!(file.exists() && signature_path(&file).exists());

    let loaded = scan(dir.path());
    assert_eq!(loaded.len(), 1);
    assert!(loaded[0].signed && loaded[0].error.is_none());
    let info = plugins::info(&loaded[0], &HashSet::new());
    assert!(info.signed);
    assert_eq!(info.usage_scripts, ["Acme Gateway balance"]);

    let listed = catalog_plugins::list(&[entry("1.0.0")], &loaded);
    assert_eq!(listed[0].installed_version.as_deref(), Some("1.0.0"));
}

#[test]
fn a_tampered_download_is_rejected_with_a_coded_error() {
    let dir = tempfile::tempdir().unwrap();
    let tampered = SIGNED.replace("dashboard/balance", "steal");
    let err = install_verified(
        dir.path(),
        &entry("1.0.0"),
        tampered.as_bytes(),
        SIGNED_SIG,
        TEST_PUBKEY,
        &reserved(),
    )
    .unwrap_err();
    assert_eq!(err.code(), "plugin.signature_invalid");
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "nothing written"
    );
}

#[test]
fn a_signature_from_another_key_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let err = install_verified(
        dir.path(),
        &entry("1.0.0"),
        SIGNED.as_bytes(),
        SIGNED_SIG,
        catalog::RELEASE_PUBKEY,
        &reserved(),
    )
    .unwrap_err();
    assert_eq!(err.code(), "plugin.signature_invalid");
}

#[test]
fn a_signed_plugin_that_is_not_the_indexed_one_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let err = install_verified(
        dir.path(),
        &entry("2.0.0"),
        SIGNED.as_bytes(),
        SIGNED_SIG,
        TEST_PUBKEY,
        &reserved(),
    )
    .unwrap_err();
    assert_eq!(err.code(), "plugin.catalog_mismatch");
}

#[test]
fn a_plugin_tampered_on_disk_is_invalid() {
    let dir = tempfile::tempdir().unwrap();
    install_verified(
        dir.path(),
        &entry("1.0.0"),
        SIGNED.as_bytes(),
        SIGNED_SIG,
        TEST_PUBKEY,
        &reserved(),
    )
    .unwrap();
    let file = dir.path().join("acme-usage").join("plugin.json");
    std::fs::write(&file, SIGNED.replace("Acme Gateway balance", "Evil")).unwrap();
    let loaded = scan(dir.path());
    assert!(loaded[0].manifest.is_none());
    assert!(loaded[0]
        .error
        .as_deref()
        .is_some_and(|e| e.contains("signature")));
}

#[test]
fn local_plugins_stay_allowed_but_unsigned_and_are_not_replaced() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("acme-usage.json"), SAMPLE_USAGE).unwrap();
    let loaded = scan(dir.path());
    assert!(loaded[0].manifest.is_some() && !loaded[0].signed);
    assert!(!plugins::info(&loaded[0], &HashSet::new()).signed);

    let err = install_verified(
        dir.path(),
        &entry("1.0.0"),
        SIGNED.as_bytes(),
        SIGNED_SIG,
        TEST_PUBKEY,
        &reserved(),
    )
    .unwrap_err();
    assert_eq!(err.code(), "plugin.local_conflict");
    // Local plugins cannot be removed through the catalog either.
    assert!(catalog_plugins::remove(dir.path(), "acme-usage").is_err());
    assert!(dir.path().join("acme-usage.json").exists());
}

#[test]
fn catalog_plugins_can_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    install_verified(
        dir.path(),
        &entry("1.0.0"),
        SIGNED.as_bytes(),
        SIGNED_SIG,
        TEST_PUBKEY,
        &reserved(),
    )
    .unwrap();
    catalog_plugins::remove(dir.path(), "acme-usage").unwrap();
    assert!(scan(dir.path()).is_empty());
    assert!(catalog_plugins::remove(dir.path(), "../x").is_err());
}

#[test]
fn catalog_plugin_entries_need_https() {
    let doc = serde_json::json!({
        "format": catalog::CATALOG_FORMAT, "version": 1, "generatedAt": "x",
        "plugins": [{ "id": "p", "name": "P", "version": "1", "url": "http://example.com/p.json" }]
    });
    assert!(catalog::parse(doc.to_string().as_bytes()).is_err());
    assert!(catalog::bundled()
        .plugins
        .iter()
        .all(|p| p.url.starts_with("https://")));
}

// ---------------------------------------------------------------------------
// CA-20: usage-script templates
// ---------------------------------------------------------------------------

#[test]
fn the_sample_plugin_adds_a_template_only_while_enabled() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("acme-usage.json"), SAMPLE_USAGE).unwrap();
    let loaded = scan(dir.path());

    let mut enabled = HashSet::new();
    assert!(plugins::usage_templates(&loaded, &enabled).is_empty());
    enabled.insert("acme-usage".to_string());
    let templates = plugins::usage_templates(&loaded, &enabled);
    assert_eq!(templates.len(), 1);
    assert_eq!(templates[0].plugin_id, "acme-usage");
    assert_eq!(templates[0].template.name, "Acme Gateway balance");
    assert_eq!(templates[0].template.timeout, Some(10));
    assert!(templates[0].template.code.contains("{{baseUrl}}"));
    enabled.clear();
    assert!(plugins::usage_templates(&loaded, &enabled).is_empty());
}

#[test]
fn usage_templates_are_validated() {
    let doc = |scripts: serde_json::Value| {
        serde_json::json!({
            "format": "cc-switch-plugin", "schemaVersion": 1,
            "id": "t", "name": "T", "version": "1", "usageScripts": scripts
        })
        .to_string()
    };
    let ok = doc(serde_json::json!([{ "id": "a", "name": "A", "code": "({})" }]));
    assert!(plugins::parse_manifest(ok.as_bytes(), &reserved()).is_ok());
    for bad in [
        serde_json::json!([{ "id": "A B", "name": "A", "code": "({})" }]),
        serde_json::json!([{ "id": "a", "name": "", "code": "({})" }]),
        serde_json::json!([{ "id": "a", "name": "A", "code": " " }]),
        serde_json::json!([{ "id": "a", "name": "A", "code": "({})", "timeout": 600 }]),
        serde_json::json!([{ "id": "a", "name": "A", "code": "({})" },
                           { "id": "a", "name": "B", "code": "({})" }]),
        serde_json::json!([{ "id": "a", "name": "A", "code": "({})", "run": "rm -rf /" }]),
        serde_json::json!([{ "id": "a", "name": "A", "code": "x".repeat(70 * 1024) }]),
    ] {
        let text = doc(bad.clone());
        assert!(
            plugins::parse_manifest(text.as_bytes(), &reserved()).is_err(),
            "{bad}"
        );
    }
}
