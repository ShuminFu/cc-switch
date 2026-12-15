//! The fork's own release channel (CCS-013).
//!
//! Fork builds must never install upstream's releases: upstream refuses the
//! fork's newer database schema, and its settings code drops fork-only keys.
//! So the updater trusts only the fork's minisign key and only fetches the
//! fork's `latest.json` (both in `tauri.conf.json` `plugins.updater`), and the
//! remote preset catalog has its own key and URL (`services::catalog`).
//!
//! Until the maintainer has generated the fork updater key, `tauri.conf.json`
//! holds a placeholder and the in-app updater refuses to check or install
//! (fail safe) instead of trusting a key nobody controls. See
//! docs/security/key-management.md.

/// The repository that publishes fork releases (tests check every fork URL
/// against it).
#[cfg(test)]
pub const FORK_REPOSITORY: &str = "ShuminFu/cc-switch";

/// The fork's GitHub releases page.
pub const FORK_RELEASES_URL: &str = "https://github.com/ShuminFu/cc-switch/releases";

/// Key id of upstream's (farion1231/cc-switch) updater key. A fork build that
/// trusts it would install upstream's releases over itself.
pub const UPSTREAM_UPDATER_KEY_ID: &str = "C8028C9A573928E3";

/// Why `pubkey` (the base64 `.pub` file Tauri expects in
/// `plugins.updater.pubkey`) must not be used by a fork build, or `None`
/// when it is a usable fork key.
pub fn updater_key_problem(pubkey: &str) -> Option<String> {
    use base64::Engine;
    let Some(key_line) = base64::engine::general_purpose::STANDARD
        .decode(pubkey.trim())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|text| text.lines().nth(1).map(|l| l.trim().to_string()))
    else {
        return Some(not_configured());
    };
    match crate::services::catalog::minisign_key_id(&key_line) {
        None => Some(not_configured()),
        Some(id) if id == UPSTREAM_UPDATER_KEY_ID => Some(format!(
            "This build trusts upstream's updater key ({id}); fork builds must use the fork key. \
             Download updates from {FORK_RELEASES_URL}"
        )),
        Some(_) => None,
    }
}

fn not_configured() -> String {
    format!(
        "In-app updates are not configured for this build (no fork updater key). \
         Download updates from {FORK_RELEASES_URL}"
    )
}

/// Fails unless the running build's updater key is a usable fork key.
pub fn ensure_updater_configured<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<(), String> {
    let pubkey = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|updater| updater.get("pubkey"))
        .and_then(|key| key.as_str())
        .unwrap_or_default();
    match updater_key_problem(pubkey) {
        Some(problem) => {
            log::warn!("[updater] {problem}");
            Err(problem)
        }
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    const UPSTREAM_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEM4MDI4QzlBNTczOTI4RTMKUldUaktEbFhtb3dDeUM5US9kT0FmdGR5Ti9vQzcwa2dTMlpibDVDUmQ2M0VGTzVOWnd0SGpFVlEK";
    /// Test-only key (secret key not kept), the same one catalog tests use.
    const TEST_KEY_LINE: &str = "RWSGmZsfeFIsiSCs/JSRfD8/Lfp1OFnCiEfSB6W7e0kULAVKwBncgFFT";

    fn pub_file(key_line: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(format!(
            "untrusted comment: minisign public key\n{key_line}\n"
        ))
    }

    fn updater_config() -> serde_json::Value {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        conf["plugins"]["updater"].clone()
    }

    #[test]
    fn releases_url_matches_the_fork_repository() {
        assert_eq!(
            FORK_RELEASES_URL,
            format!("https://github.com/{FORK_REPOSITORY}/releases")
        );
    }

    #[test]
    fn upstream_key_is_refused() {
        let problem = updater_key_problem(UPSTREAM_PUBKEY).expect("upstream key refused");
        assert!(problem.contains(UPSTREAM_UPDATER_KEY_ID), "{problem}");
    }

    #[test]
    fn placeholder_and_garbage_count_as_not_configured() {
        for key in ["", "not base64!", &pub_file("REPLACE_ME")] {
            let problem = updater_key_problem(key).expect("refused");
            assert!(problem.contains("not configured"), "{problem}");
        }
    }

    #[test]
    fn a_real_fork_key_is_accepted() {
        assert_eq!(updater_key_problem(&pub_file(TEST_KEY_LINE)), None);
    }

    /// The shipped config never trusts upstream's key, so upstream's
    /// latest.json (signed with it) cannot verify, and it only fetches
    /// manifests the fork publishes.
    #[test]
    fn shipped_updater_config_is_fork_owned() {
        let updater = updater_config();
        let pubkey = updater["pubkey"].as_str().unwrap();
        assert_ne!(pubkey, UPSTREAM_PUBKEY);
        if let Some(problem) = updater_key_problem(pubkey) {
            assert!(
                problem.contains("not configured"),
                "updater key must be a fork key or the placeholder: {problem}"
            );
        }
        let endpoints = updater["endpoints"].as_array().unwrap();
        assert!(!endpoints.is_empty());
        let prefix = format!("https://github.com/{FORK_REPOSITORY}/");
        for endpoint in endpoints {
            let endpoint = endpoint.as_str().unwrap();
            assert!(
                endpoint.starts_with(&prefix),
                "updater endpoint {endpoint} is not served by {FORK_REPOSITORY}"
            );
        }
    }

    /// A manifest signature made with upstream's key never verifies against a
    /// key the fork build could trust: minisign checks the key id first.
    #[test]
    fn upstream_signature_fails_against_a_fork_key() {
        let engine = base64::engine::general_purpose::STANDARD;
        // Signature blob: "ED" + upstream key id (little endian) + 64 bytes.
        let mut blob = b"ED".to_vec();
        let mut id = (0..8)
            .map(|i| u8::from_str_radix(&UPSTREAM_UPDATER_KEY_ID[i * 2..i * 2 + 2], 16).unwrap())
            .collect::<Vec<_>>();
        id.reverse();
        blob.extend(id);
        blob.extend([7u8; 64]);
        let signature = format!(
            "untrusted comment: signature from upstream\n{}\ntrusted comment: x\n{}\n",
            engine.encode(&blob),
            engine.encode([9u8; 64])
        );
        let err = crate::services::catalog::verify_minisign(TEST_KEY_LINE, b"{}", &signature)
            .expect_err("upstream-signed manifest must not verify");
        assert!(!err.is_empty());
    }
}
