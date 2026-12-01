//! Signed deep links (SR-03).
//!
//! A `ccswitch://` link may carry a `sig` parameter: the base64 (standard or
//! URL-safe) of a minisign signature file over the link's *canonical
//! message*:
//!
//! ```text
//! ccswitch-deeplink-v1
//! <host><path>            e.g. v1/import
//! <key>=<value>           every other query parameter, percent-decoded,
//! ...                     sorted by key then value, one per line
//! ```
//!
//! The canonical form ignores parameter order and percent-encoding, so a
//! link stays valid when an OS or browser re-encodes it. Sign it with
//! `minisign -S -m message.txt`; `scripts/sign-deeplink.mjs` prints the
//! message and attaches the signature (see `docs/dev/deeplinks.md`).
//!
//! Verification uses the user's `trustedDeeplinkKeys` setting:
//!
//! * no `sig` → [`SignatureStatus::Unsigned`] (the dialog shows a warning);
//! * signed by a key that is not trusted → [`SignatureStatus::UnknownKey`]
//!   (warning, like unsigned);
//! * signed by a trusted key and valid → [`SignatureStatus::Verified`] (badge);
//! * signed by a trusted key but the content was changed, or a malformed
//!   `sig` → rejected with `deeplink.signature_invalid`.

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::AppError;

pub const SIG_PARAM: &str = "sig";
const CONTEXT: &str = "ccswitch-deeplink-v1";

/// Signature state of a parsed deep link, shown by the import dialog.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureStatus {
    Verified,
    Unsigned,
    UnknownKey,
}

/// The bytes a deep link signature covers.
pub fn canonical_message(url: &Url) -> Vec<u8> {
    let mut pairs: Vec<(String, String)> = url
        .query_pairs()
        .into_owned()
        .filter(|(k, _)| k != SIG_PARAM)
        .collect();
    pairs.sort();
    let mut out = format!(
        "{CONTEXT}\n{}{}\n",
        url.host_str().unwrap_or(""),
        url.path()
    );
    for (k, v) in pairs {
        out.push_str(&k);
        out.push('=');
        out.push_str(&v);
        out.push('\n');
    }
    out.into_bytes()
}

fn invalid(detail: impl std::fmt::Display) -> AppError {
    AppError::localized(
        "deeplink.signature_invalid",
        format!("深链接签名无效，链接可能已被篡改：{detail}"),
        format!(
            "The deep link signature is invalid; the link may have been tampered with: {detail}"
        ),
    )
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(s))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(s))
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(s))
        .ok()
}

/// The 8-byte key id inside a minisign key or signature line
/// (`alg(2) || key id(8) || ...`).
fn key_id_of_line(line: &str) -> Option<[u8; 8]> {
    let bytes = b64_decode(line)?;
    bytes.get(2..10)?.try_into().ok()
}

fn last_non_comment_line(text: &str) -> Option<&str> {
    text.lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty() && !l.starts_with("untrusted comment:"))
}

/// A trusted public key: accepts the bare minisign key line (`RW...`), a
/// whole `.pub` file, or the base64 of a `.pub` file (tauri signer format).
pub struct TrustedKey {
    key: minisign_verify::PublicKey,
    id: [u8; 8],
}

impl TrustedKey {
    pub fn parse(input: &str) -> Result<Self, AppError> {
        let input = input.trim();
        let text = if input.contains("untrusted comment:") {
            input.to_string()
        } else if let Some(decoded) = b64_decode(input)
            .and_then(|b| String::from_utf8(b).ok())
            .filter(|t| t.contains("untrusted comment:"))
        {
            decoded
        } else {
            input.to_string()
        };
        let line = last_non_comment_line(&text)
            .ok_or_else(|| AppError::InvalidInput("empty public key".into()))?;
        let key = minisign_verify::PublicKey::from_base64(line)
            .map_err(|e| AppError::InvalidInput(format!("invalid minisign public key: {e}")))?;
        let id = key_id_of_line(line)
            .ok_or_else(|| AppError::InvalidInput("invalid minisign public key".into()))?;
        Ok(Self { key, id })
    }

    /// Hex key id, as printed by `minisign -G`.
    pub fn id_hex(&self) -> String {
        self.id.iter().rev().map(|b| format!("{b:02X}")).collect()
    }
}

/// Parse the configured keys, skipping (and logging) invalid entries.
pub fn parse_trusted_keys(keys: &[String]) -> Vec<TrustedKey> {
    keys.iter()
        .filter(|k| !k.trim().is_empty())
        .filter_map(|k| match TrustedKey::parse(k) {
            Ok(key) => Some(key),
            Err(e) => {
                log::warn!("[deeplink] ignoring invalid trusted key: {e}");
                None
            }
        })
        .collect()
}

/// Verify the `sig` parameter of `url` against `trusted` keys. Returns the
/// status and, when verified, the signer's key id.
pub fn verify(
    url: &Url,
    trusted: &[TrustedKey],
) -> Result<(SignatureStatus, Option<String>), AppError> {
    let sigs: Vec<String> = url
        .query_pairs()
        .filter(|(k, _)| k == SIG_PARAM)
        .map(|(_, v)| v.into_owned())
        .collect();
    let sig_b64 = match sigs.as_slice() {
        [] => return Ok((SignatureStatus::Unsigned, None)),
        [one] => one,
        _ => return Err(invalid("more than one 'sig' parameter")),
    };
    let text = b64_decode(sig_b64)
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| invalid("'sig' is not base64 text"))?;
    let signature = minisign_verify::Signature::decode(&text).map_err(invalid)?;
    let sig_line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("untrusted comment:"))
        .ok_or_else(|| invalid("empty signature"))?;
    let sig_id = key_id_of_line(sig_line).ok_or_else(|| invalid("malformed signature"))?;

    let Some(key) = trusted.iter().find(|k| k.id == sig_id) else {
        return Ok((SignatureStatus::UnknownKey, None));
    };
    key.key
        .verify(&canonical_message(url), &signature, false)
        .map_err(invalid)?;
    Ok((SignatureStatus::Verified, Some(key.id_hex())))
}

static DB: std::sync::OnceLock<std::sync::Arc<crate::database::Database>> =
    std::sync::OnceLock::new();

/// Give the verifier access to the database (team subscription keys).
pub fn attach_db(db: std::sync::Arc<crate::database::Database>) {
    let _ = DB.set(db);
}

/// Keys from the `trustedDeeplinkKeys` setting plus the public keys of the
/// user's team subscriptions (TS-03).
pub fn configured_trusted_keys() -> Vec<TrustedKey> {
    let mut keys = crate::settings::get_settings()
        .trusted_deeplink_keys
        .unwrap_or_default();
    if let Some(db) = DB.get() {
        keys.extend(crate::services::team_bundle::subscription_public_keys(db));
    }
    parse_trusted_keys(&keys)
}

/// Test helpers: a minimal minisign signer (ring Ed25519 + BLAKE2b-512), so
/// tests and fuzz seeds can produce real signatures.
#[cfg(test)]
pub(crate) mod test_signer {
    use super::*;
    use blake2::Digest;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    pub struct Signer {
        pair: Ed25519KeyPair,
        id: [u8; 8],
    }

    impl Signer {
        pub fn new(seed: u8) -> Self {
            let pair = Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
            Self {
                pair,
                id: [seed, 1, 2, 3, 4, 5, 6, 7],
            }
        }

        /// The `RW...` public key line.
        pub fn public_key_line(&self) -> String {
            let mut bytes = b"Ed".to_vec();
            bytes.extend_from_slice(&self.id);
            bytes.extend_from_slice(self.pair.public_key().as_ref());
            base64::engine::general_purpose::STANDARD.encode(bytes)
        }

        /// A minisign signature file (prehashed `ED` algorithm) over `msg`.
        pub fn sign(&self, msg: &[u8]) -> String {
            let hash = blake2::Blake2b512::digest(msg);
            let sig = self.pair.sign(&hash);
            let mut line = b"ED".to_vec();
            line.extend_from_slice(&self.id);
            line.extend_from_slice(sig.as_ref());
            let trusted = "trusted comment: team links";
            let comment = trusted.trim_start_matches("trusted comment: ");
            let mut global_msg = sig.as_ref().to_vec();
            global_msg.extend_from_slice(comment.as_bytes());
            let global = self.pair.sign(&global_msg);
            let b64 = &base64::engine::general_purpose::STANDARD;
            format!(
                "untrusted comment: signature from cc-switch test\n{}\n{trusted}\n{}\n",
                b64.encode(line),
                b64.encode(global.as_ref())
            )
        }

        /// `url` with a `sig` parameter appended.
        pub fn sign_url(&self, url: &str) -> String {
            let parsed = Url::parse(url).unwrap();
            let file = self.sign(&canonical_message(&parsed));
            let sig = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(file);
            format!("{url}&{SIG_PARAM}={sig}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_signer::Signer;
    use super::*;

    const LINK: &str = "ccswitch://v1/import?resource=provider&app=claude&name=Team%20Gateway&endpoint=https%3A%2F%2Fllm.corp.example&apiKey=sk-team";

    fn keys(signers: &[&Signer]) -> Vec<TrustedKey> {
        parse_trusted_keys(
            &signers
                .iter()
                .map(|s| s.public_key_line())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn unsigned_links_are_reported_as_unsigned() {
        let url = Url::parse(LINK).unwrap();
        let (status, id) = verify(&url, &keys(&[&Signer::new(1)])).unwrap();
        assert_eq!(status, SignatureStatus::Unsigned);
        assert!(id.is_none());
    }

    #[test]
    fn valid_signature_from_trusted_key_is_verified() {
        let signer = Signer::new(7);
        let url = Url::parse(&signer.sign_url(LINK)).unwrap();
        let (status, id) = verify(&url, &keys(&[&Signer::new(1), &signer])).unwrap();
        assert_eq!(status, SignatureStatus::Verified);
        assert_eq!(id.as_deref(), Some("0706050403020107"));
    }

    #[test]
    fn reordered_or_reencoded_parameters_still_verify() {
        let signer = Signer::new(9);
        let signed = signer.sign_url(LINK);
        let sig = signed.rsplit_once("&sig=").unwrap().1;
        let reordered = format!(
            "ccswitch://v1/import?sig={sig}&apiKey=sk-team&endpoint=https://llm.corp.example&name=Team+Gateway&app=claude&resource=provider"
        );
        let (status, _) = verify(&Url::parse(&reordered).unwrap(), &keys(&[&signer])).unwrap();
        assert_eq!(status, SignatureStatus::Verified);
    }

    #[test]
    fn tampered_signed_link_is_rejected() {
        let signer = Signer::new(3);
        let signed = signer.sign_url(LINK);
        for tampered in [
            signed.replace("llm.corp.example", "evil.example"),
            signed.replace("apiKey=sk-team", "apiKey=sk-attacker"),
            format!("{signed}&notes=injected"),
        ] {
            let err = verify(&Url::parse(&tampered).unwrap(), &keys(&[&signer])).unwrap_err();
            match err {
                AppError::Localized { key, .. } => assert_eq!(key, "deeplink.signature_invalid"),
                other => panic!("unexpected error {other:?}"),
            }
        }
    }

    #[test]
    fn malformed_or_duplicate_sig_is_rejected() {
        let signer = Signer::new(4);
        let trusted = keys(&[&signer]);
        for bad in [
            format!("{LINK}&sig=%%%"),
            format!("{LINK}&sig=bm90IGEgc2lnbmF0dXJl"),
            format!("{}&sig=abc", signer.sign_url(LINK)),
        ] {
            assert!(
                verify(&Url::parse(&bad).unwrap(), &trusted).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn signature_from_unknown_key_is_a_warning_not_an_error() {
        let stranger = Signer::new(5);
        let url = Url::parse(&stranger.sign_url(LINK)).unwrap();
        let (status, _) = verify(&url, &keys(&[&Signer::new(6)])).unwrap();
        assert_eq!(status, SignatureStatus::UnknownKey);
        let (status, _) = verify(&url, &[]).unwrap();
        assert_eq!(status, SignatureStatus::UnknownKey);
    }

    #[test]
    fn team_subscription_keys_verify_links() {
        let signer = Signer::new(11);
        let pub_file = format!(
            "untrusted comment: minisign public key\n{}\n",
            signer.public_key_line()
        );
        let tauri_key = base64::engine::general_purpose::STANDARD.encode(pub_file);
        let db = crate::database::Database::memory().unwrap();
        db.set_setting(
            "team_subscriptions",
            &serde_json::json!([{"id": "t1", "name": "Team", "url": "https://x", "publicKey": tauri_key}])
                .to_string(),
        )
        .unwrap();
        let keys = parse_trusted_keys(&crate::services::team_bundle::subscription_public_keys(&db));
        assert_eq!(keys.len(), 1);
        let url = Url::parse(&signer.sign_url(LINK)).unwrap();
        assert_eq!(verify(&url, &keys).unwrap().0, SignatureStatus::Verified);
    }

    /// Same vector as `scripts/sign-deeplink.mjs message` (keep in sync).
    #[test]
    fn canonical_message_vector() {
        let url = Url::parse(
            "ccswitch://v1/import?resource=provider&name=Team+A%2FB&app=claude&endpoint=https%3A%2F%2Fx.example&sig=zzz",
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(canonical_message(&url)).unwrap(),
            "ccswitch-deeplink-v1\nv1/import\napp=claude\nendpoint=https://x.example\nname=Team A/B\nresource=provider\n"
        );
    }

    #[test]
    fn trusted_key_formats() {
        let signer = Signer::new(8);
        let line = signer.public_key_line();
        let file = format!("untrusted comment: minisign public key\n{line}\n");
        let tauri = base64::engine::general_purpose::STANDARD.encode(&file);
        for input in [line.clone(), file, tauri] {
            let key = TrustedKey::parse(&input).unwrap();
            assert_eq!(key.id, [8, 1, 2, 3, 4, 5, 6, 7]);
        }
        assert!(TrustedKey::parse("not a key").is_err());
        assert_eq!(
            parse_trusted_keys(&["junk".into(), line, " ".into()]).len(),
            1
        );
    }
}
