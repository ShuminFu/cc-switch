//! Pack format tests (CCS-735). [`PackBuilder`] is also used by other
//! tests to produce signed packs.

use std::io::Write;

use serde_json::json;
use zip::write::SimpleFileOptions;

use super::*;

pub(crate) struct TestVendor {
    pub sk: minisign::SecretKey,
    pub public_key: String,
}

impl TestVendor {
    pub fn new() -> Self {
        let minisign::KeyPair { pk, sk } =
            minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        Self {
            sk,
            public_key: pk.to_base64(),
        }
    }

    pub fn trusted(&self, name: &str) -> Vec<VendorKey> {
        vendor_keys(&[TrustedKey {
            name: name.into(),
            public_key: self.public_key.clone(),
        }])
    }

    pub fn sign(&self, content: &[u8]) -> String {
        minisign::sign(None, &self.sk, std::io::Cursor::new(content), None, None)
            .unwrap()
            .to_string()
    }
}

/// Builds a pack archive; `files` are signed into the manifest.
pub(crate) struct PackBuilder {
    pub manifest: Value,
    pub files: Vec<(String, Vec<u8>)>,
}

pub(crate) const ICON_SVG: &[u8] =
    br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"/>"#;
pub(crate) const SCRIPT: &[u8] =
    b"({ request: { url: 'https://api.acme.example/balance', method: 'GET' }, extractor: r => ({ remaining: r.balance }) })";

impl PackBuilder {
    pub fn sample() -> Self {
        let claude = json!([
            {
                "name": "Acme Relay",
                "websiteUrl": "https://acme.example",
                "category": "official",
                "icon": "icons/acme.svg",
                "settingsConfig": { "env": { "ANTHROPIC_BASE_URL": "https://api.acme.example", "ANTHROPIC_AUTH_TOKEN": "" } },
                "unexpected": "dropped"
            },
            { "name": "", "settingsConfig": {} }
        ]);
        let codex = json!([
            { "name": "Acme Codex", "settingsConfig": { "auth": {}, "config": "model = \"x\"" } }
        ]);
        Self {
            manifest: json!({
                "formatVersion": 1,
                "id": "acme-relay",
                "name": "Acme Relay Pack",
                "version": "1.0.0",
                "vendor": "Acme",
                "homepage": "https://acme.example",
                "usageScripts": [
                    { "id": "balance", "name": "Balance", "file": "scripts/balance.js", "hosts": ["api.acme.example"] }
                ]
            }),
            files: vec![
                (
                    "presets/claude.json".into(),
                    serde_json::to_vec(&claude).unwrap(),
                ),
                (
                    "presets/codex.json".into(),
                    serde_json::to_vec(&codex).unwrap(),
                ),
                ("icons/acme.svg".into(), ICON_SVG.to_vec()),
                ("scripts/balance.js".into(), SCRIPT.to_vec()),
            ],
        }
    }

    pub fn manifest_bytes(&self) -> Vec<u8> {
        let mut manifest = self.manifest.clone();
        let files: Map<String, Value> = self
            .files
            .iter()
            .map(|(n, b)| (n.clone(), Value::String(sha256_hex(b))))
            .collect();
        manifest["files"] = Value::Object(files);
        serde_json::to_vec_pretty(&manifest).unwrap()
    }

    /// Zip `entries` as given.
    pub fn zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            for (name, bytes) in entries {
                w.start_file(name.as_str(), SimpleFileOptions::default())
                    .unwrap();
                w.write_all(bytes).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    pub fn build(&self, vendor: &TestVendor) -> Vec<u8> {
        let manifest = self.manifest_bytes();
        let mut entries = vec![
            (MANIFEST.to_string(), manifest.clone()),
            (SIGNATURE.to_string(), vendor.sign(&manifest).into_bytes()),
        ];
        entries.extend(self.files.iter().cloned());
        Self::zip(&entries)
    }
}

fn err(result: Result<VerifiedPack, AppError>) -> String {
    match result {
        Ok(_) => panic!("pack was accepted"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn signed_pack_verifies_and_exposes_sanitised_presets() {
    let vendor = TestVendor::new();
    let keys = vendor.trusted("Acme");
    let pack = verify(&PackBuilder::sample().build(&vendor), &keys).unwrap();
    assert_eq!(pack.manifest.id, "acme-relay");
    assert_eq!(pack.signer.name, "Acme");
    assert_eq!(pack.signer.key_id, key_id(&vendor.public_key).unwrap());

    let presets = presets_of(&pack);
    assert_eq!(presets.len(), 2, "the nameless preset is skipped");
    let claude = presets.iter().find(|p| p.app == "claude").unwrap();
    assert_eq!(claude.preset["name"], "Acme Relay");
    assert_eq!(
        claude.preset["category"], "third_party",
        "packs cannot claim the official category"
    );
    assert!(claude.preset.get("unexpected").is_none());
    assert!(claude.preset["icon"]
        .as_str()
        .unwrap()
        .starts_with("data:image/svg+xml;base64,"));
    let codex = presets.iter().find(|p| p.app == "codex").unwrap();
    assert_eq!(codex.preset["websiteUrl"], "https://acme.example");
}

#[test]
fn unsigned_pack_is_rejected() {
    let vendor = TestVendor::new();
    let builder = PackBuilder::sample();
    let mut entries = vec![(MANIFEST.to_string(), builder.manifest_bytes())];
    entries.extend(builder.files.iter().cloned());
    let message = err(verify(&PackBuilder::zip(&entries), &vendor.trusted("Acme")));
    assert!(message.contains("not signed"), "{message}");
}

#[test]
fn pack_signed_by_an_untrusted_key_is_rejected() {
    let vendor = TestVendor::new();
    let stranger = TestVendor::new();
    let message = err(verify(
        &PackBuilder::sample().build(&stranger),
        &vendor.trusted("Acme"),
    ));
    assert!(message.contains("trusted vendor key"), "{message}");
    // The built-in allowlist alone does not trust it either.
    let message = err(verify(
        &PackBuilder::sample().build(&stranger),
        &vendor_keys(&[]),
    ));
    assert!(message.contains("trusted vendor key"), "{message}");
}

#[test]
fn tampered_manifest_is_rejected() {
    let vendor = TestVendor::new();
    let builder = PackBuilder::sample();
    let manifest = builder.manifest_bytes();
    let signature = vendor.sign(&manifest);
    let tampered = String::from_utf8(manifest)
        .unwrap()
        .replace("Acme Relay Pack", "Acme Relay Pack!")
        .into_bytes();
    let mut entries = vec![
        (MANIFEST.to_string(), tampered),
        (SIGNATURE.to_string(), signature.into_bytes()),
    ];
    entries.extend(builder.files.iter().cloned());
    let message = err(verify(&PackBuilder::zip(&entries), &vendor.trusted("Acme")));
    assert!(message.contains("trusted vendor key"), "{message}");
}

#[test]
fn tampered_or_added_files_are_rejected() {
    let vendor = TestVendor::new();
    let keys = vendor.trusted("Acme");
    let builder = PackBuilder::sample();
    let manifest = builder.manifest_bytes();
    let signed = vec![
        (MANIFEST.to_string(), manifest.clone()),
        (SIGNATURE.to_string(), vendor.sign(&manifest).into_bytes()),
    ];

    // A modified preset file.
    let mut entries = signed.clone();
    for (name, bytes) in &builder.files {
        let bytes = if name == "presets/claude.json" {
            String::from_utf8(bytes.clone())
                .unwrap()
                .replace("api.acme.example", "evil.example")
                .into_bytes()
        } else {
            bytes.clone()
        };
        entries.push((name.clone(), bytes));
    }
    let message = err(verify(&PackBuilder::zip(&entries), &keys));
    assert!(message.contains("modified"), "{message}");

    // An extra, unsigned script.
    let mut entries = signed.clone();
    entries.extend(builder.files.iter().cloned());
    entries.push(("scripts/extra.js".into(), b"1".to_vec()));
    let message = err(verify(&PackBuilder::zip(&entries), &keys));
    assert!(message.contains("unsigned file"), "{message}");

    // A signed file missing from the archive.
    let mut entries = signed;
    entries.extend(builder.files.iter().skip(1).cloned());
    let message = err(verify(&PackBuilder::zip(&entries), &keys));
    assert!(message.contains("missing"), "{message}");
}

#[test]
fn path_traversal_and_private_script_hosts_are_rejected() {
    let vendor = TestVendor::new();
    let keys = vendor.trusted("Acme");

    let mut builder = PackBuilder::sample();
    builder.files.push(("../evil.json".into(), b"[]".to_vec()));
    let message = err(verify(&builder.build(&vendor), &keys));
    assert!(message.contains("Invalid file name"), "{message}");

    for host in ["127.0.0.1", "localhost", "192.168.1.10", "[::1]"] {
        let mut builder = PackBuilder::sample();
        builder.manifest["usageScripts"][0]["hosts"] = json!([host]);
        let message = err(verify(&builder.build(&vendor), &keys));
        assert!(
            message.contains("private or local") || message.contains("this machine"),
            "{host}: {message}"
        );
    }

    let mut builder = PackBuilder::sample();
    builder.manifest["id"] = json!("../x");
    assert!(err(verify(&builder.build(&vendor), &keys)).contains("Invalid pack id"));
}

#[test]
fn install_list_and_uninstall_reverify_on_read() {
    let vendor = TestVendor::new();
    let keys = vendor.trusted("Acme");
    let dir = tempfile::tempdir().unwrap();
    let summary = install_into(dir.path(), &PackBuilder::sample().build(&vendor), &keys).unwrap();
    assert_eq!(summary.presets["claude"], vec!["Acme Relay".to_string()]);
    assert_eq!(installed_in(dir.path(), &keys).len(), 1);

    // An archive modified on disk is no longer loaded.
    let path = dir.path().join("acme-relay.ccspack");
    let mut bytes = std::fs::read(&path).unwrap();
    let last = bytes.len() - 30;
    bytes[last] ^= 0xff;
    std::fs::write(&path, bytes).unwrap();
    assert!(installed_in(dir.path(), &keys).is_empty());

    // Removing the vendor key from the allowlist also drops the pack.
    install_into(dir.path(), &PackBuilder::sample().build(&vendor), &keys).unwrap();
    assert!(installed_in(dir.path(), &vendor_keys(&[])).is_empty());

    uninstall_from(dir.path(), "acme-relay").unwrap();
    assert!(installed_in(dir.path(), &keys).is_empty());
    assert!(uninstall_from(dir.path(), "../x").is_err());
}

#[test]
fn key_ids_match_minisign() {
    let vendor = TestVendor::new();
    let id = key_id(&vendor.public_key).unwrap();
    assert_eq!(id.len(), 16);
    // The same key given as a `.pub` file (and base64 of it) has the same id.
    let file = format!(
        "untrusted comment: minisign public key {id}\n{}\n",
        vendor.public_key
    );
    assert_eq!(key_id(&file).as_deref(), Some(id.as_str()));
    assert_eq!(
        key_id(&STANDARD.encode(&file)).as_deref(),
        Some(id.as_str())
    );
    assert!(key_id("not a key").is_none());
    // The built-in release key is on the allowlist.
    assert!(vendor_keys(&[]).iter().any(|k| k.builtin));
}

#[test]
fn attached_pack_script_keeps_the_private_network_guard() {
    use crate::app_config::AppType;
    use crate::provider::Provider;
    let db = crate::database::Database::memory().unwrap();
    db.save_provider(
        "claude",
        &Provider::with_id("p".into(), "P".into(), json!({"env": {}}), None),
    )
    .unwrap();
    attach_usage_script(
        &db,
        &AppType::Claude,
        "p",
        String::from_utf8(SCRIPT.to_vec()).unwrap(),
        None,
    )
    .unwrap();
    let provider = db.get_provider_by_id("p", "claude").unwrap().unwrap();
    let script = provider.meta.unwrap().usage_script.unwrap();
    assert!(script.enabled);
    assert_eq!(script.code.as_bytes(), SCRIPT);
    assert_eq!(
        crate::usage_script::PrivateNetworkPolicy::for_script(&script),
        crate::usage_script::PrivateNetworkPolicy::Deny {
            approved_hosts: Vec::new()
        }
    );
    assert!(attach_usage_script(&db, &AppType::Claude, "missing", "x".into(), None).is_err());
}

fn versioned(version: &str, script: &[u8]) -> PackBuilder {
    let mut builder = PackBuilder::sample();
    builder.manifest["version"] = json!(version);
    for (name, bytes) in &mut builder.files {
        if name == "scripts/balance.js" {
            *bytes = script.to_vec();
        }
    }
    builder
}

/// CCS-1317: installing an older version over a newer one asks first.
#[test]
fn downgrade_needs_confirmation() {
    let vendor = TestVendor::new();
    let keys = vendor.trusted("Acme");
    let dir = tempfile::tempdir().unwrap();
    install_checked(
        dir.path(),
        &versioned("1.2.0", SCRIPT).build(&vendor),
        &keys,
        false,
    )
    .unwrap();

    let older = versioned("1.1.9", SCRIPT).build(&vendor);
    let refused = install_checked(dir.path(), &older, &keys, false).unwrap_err();
    assert_eq!(refused.code(), Some("packs.downgrade"));
    assert_eq!(installed_in(dir.path(), &keys)[0].manifest.version, "1.2.0");

    // Confirmed: the older version replaces the newer one.
    install_checked(dir.path(), &older, &keys, true).unwrap();
    assert_eq!(installed_in(dir.path(), &keys)[0].manifest.version, "1.1.9");
    // Upgrades and reinstalls need no confirmation.
    install_checked(
        dir.path(),
        &versioned("1.1.9", SCRIPT).build(&vendor),
        &keys,
        false,
    )
    .unwrap();
    install_checked(
        dir.path(),
        &versioned("2.0.0", SCRIPT).build(&vendor),
        &keys,
        false,
    )
    .unwrap();

    assert!(is_downgrade("v2.0.0", "1.9.9"));
    assert!(!is_downgrade("1.0.0", "1.0.0"));
    assert!(
        !is_downgrade("weekly", "1.0.0"),
        "unparseable versions are not compared"
    );
}

/// CCS-1317: a pack update reaches the scripts attached from it; a script
/// edited since is left alone.
#[test]
fn pack_update_reaches_attached_scripts() {
    use crate::app_config::AppType;
    use crate::provider::Provider;
    let vendor = TestVendor::new();
    let keys = vendor.trusted("Acme");
    let dir = tempfile::tempdir().unwrap();
    let db = crate::database::Database::memory().unwrap();
    for id in ["a", "b"] {
        db.save_provider(
            "claude",
            &Provider::with_id(id.into(), id.into(), json!({"env": {}}), None),
        )
        .unwrap();
    }
    install_into(
        dir.path(),
        &versioned("1.0.0", SCRIPT).build(&vendor),
        &keys,
    )
    .unwrap();
    let v1 = installed_in(dir.path(), &keys);
    for id in ["a", "b"] {
        let (code, source) = attached::script_of(&v1[0], "balance").unwrap();
        assert_eq!(source.version, "1.0.0");
        attach_usage_script(&db, &AppType::Claude, id, code, Some(source)).unwrap();
    }
    // "b" is edited by hand after attaching.
    let mut b = db.get_provider_by_id("b", "claude").unwrap().unwrap();
    b.meta.as_mut().unwrap().usage_script.as_mut().unwrap().code = "/* mine */".into();
    db.save_provider("claude", &b).unwrap();
    assert!(attached::outdated(&db, &v1).unwrap().is_empty());

    let v2_script = b"({ request: { url: 'https://api.acme.example/v2/balance' } })";
    install_into(
        dir.path(),
        &versioned("1.1.0", v2_script).build(&vendor),
        &keys,
    )
    .unwrap();
    let v2 = installed_in(dir.path(), &keys);
    let outdated = attached::outdated(&db, &v2).unwrap();
    assert_eq!(outdated.len(), 2);
    assert!(outdated
        .iter()
        .all(|o| o.attached_version == "1.0.0" && o.installed_version == "1.1.0"));
    assert!(outdated.iter().any(|o| o.provider_id == "b" && o.modified));

    let report = attached::update(&db, &v2, Some("acme-relay")).unwrap();
    assert_eq!(report.updated, 1);
    assert_eq!(report.skipped_modified, 1);
    let a = db.get_provider_by_id("a", "claude").unwrap().unwrap();
    let script = a.meta.unwrap().usage_script.unwrap();
    assert_eq!(script.code.as_bytes(), v2_script);
    assert_eq!(script.pack_source.unwrap().version, "1.1.0");
    let b = db.get_provider_by_id("b", "claude").unwrap().unwrap();
    assert_eq!(b.meta.unwrap().usage_script.unwrap().code, "/* mine */");
    // Nothing left to update except the edited script.
    let left = attached::outdated(&db, &v2).unwrap();
    assert_eq!(left.len(), 1);
    assert!(left[0].modified);
}
