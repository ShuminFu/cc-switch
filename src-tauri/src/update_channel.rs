//! Update channels (CCS-801).
//!
//! The release workflow publishes two updater manifests as assets of a fixed
//! `updater` release (see `.github/workflows/release.yml`, job
//! `publish-updater-manifests`):
//!
//! - `latest.json` — stable releases only;
//! - `beta.json` — the newest of stable and pre-release (`vX.Y.Z-beta.N`).
//!
//! The channel is a device setting (`AppSettings::update_channel`); every
//! updater the backend builds goes through [`channel_updater`] so the check,
//! the download and the "is an update available" probe all agree.

use std::time::Duration;

use semver::Version;
use tauri::{AppHandle, Url};
use tauri_plugin_updater::{RemoteRelease, Updater, UpdaterExt};

const REPO: &str = "farion1231/cc-switch";

/// Release that holds the per-channel manifests at a fixed URL.
pub const MANIFEST_RELEASE_TAG: &str = "updater";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

impl UpdateChannel {
    /// Unknown or missing values fall back to stable.
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("beta") => Self::Beta,
            _ => Self::Stable,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }

    /// The channel stored in the settings.
    pub fn current() -> Self {
        Self::parse(crate::settings::get_settings().update_channel.as_deref())
    }

    /// Manifest URLs in the order the updater tries them (first success wins).
    pub fn endpoints(self) -> Vec<Url> {
        let fixed = |file: &str| {
            format!("https://github.com/{REPO}/releases/download/{MANIFEST_RELEASE_TAG}/{file}")
        };
        let urls = match self {
            Self::Stable => vec![
                fixed("latest.json"),
                // Pre-CCS-801 location; every stable release still carries it.
                format!("https://github.com/{REPO}/releases/latest/download/latest.json"),
            ],
            Self::Beta => vec![fixed("beta.json"), fixed("latest.json")],
        };
        urls.into_iter()
            .map(|u| Url::parse(&u).expect("static updater URL"))
            .collect()
    }

    /// Whether `remote` should be offered to a client on `current`.
    ///
    /// Stable never offers a pre-release, even if one ends up in a stable
    /// manifest by mistake; both channels only move forward.
    pub fn accepts(self, current: &Version, remote: &Version) -> bool {
        if remote <= current {
            return false;
        }
        match self {
            Self::Stable => remote.pre.is_empty(),
            Self::Beta => true,
        }
    }
}

/// Updater for the channel stored in the settings. `timeout` bounds the
/// manifest request (and the download, so leave it unset when installing).
pub fn channel_updater(app: &AppHandle, timeout: Option<Duration>) -> Result<Updater, String> {
    let channel = UpdateChannel::current();
    log::info!("更新通道: {}", channel.as_str());
    let mut builder = app
        .updater_builder()
        .endpoints(channel.endpoints())
        .map_err(|e| format!("初始化更新器失败: {e}"))?
        .version_comparator(move |current: Version, remote: RemoteRelease| {
            channel.accepts(&current, &remote.version)
        });
    if let Some(timeout) = timeout {
        builder = builder.timeout(timeout);
    }
    builder
        .build()
        .map_err(|e| format!("初始化更新器失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn parse_defaults_to_stable() {
        assert_eq!(UpdateChannel::parse(None), UpdateChannel::Stable);
        assert_eq!(UpdateChannel::parse(Some("")), UpdateChannel::Stable);
        assert_eq!(UpdateChannel::parse(Some("nightly")), UpdateChannel::Stable);
        assert_eq!(UpdateChannel::parse(Some("stable")), UpdateChannel::Stable);
        assert_eq!(UpdateChannel::parse(Some(" Beta ")), UpdateChannel::Beta);
    }

    #[test]
    fn stable_endpoints_never_point_at_the_beta_manifest() {
        let urls = UpdateChannel::Stable.endpoints();
        assert_eq!(
            urls[0].as_str(),
            "https://github.com/farion1231/cc-switch/releases/download/updater/latest.json"
        );
        assert!(urls.iter().all(|u| !u.as_str().contains("beta")));
        assert!(urls.iter().any(|u| u
            .as_str()
            .ends_with("/releases/latest/download/latest.json")));
    }

    #[test]
    fn beta_endpoints_try_the_beta_manifest_first() {
        let urls = UpdateChannel::Beta.endpoints();
        assert_eq!(
            urls[0].as_str(),
            "https://github.com/farion1231/cc-switch/releases/download/updater/beta.json"
        );
        assert_eq!(
            urls[1].as_str(),
            "https://github.com/farion1231/cc-switch/releases/download/updater/latest.json"
        );
    }

    #[test]
    fn beta_client_sees_beta_releases_stable_client_does_not() {
        let current = v("4.2.0");
        let beta = v("4.3.0-beta.1");
        assert!(UpdateChannel::Beta.accepts(&current, &beta));
        assert!(!UpdateChannel::Stable.accepts(&current, &beta));
    }

    #[test]
    fn both_channels_take_newer_stable_releases_and_never_downgrade() {
        for channel in [UpdateChannel::Stable, UpdateChannel::Beta] {
            assert!(channel.accepts(&v("4.2.0"), &v("4.2.1")));
            assert!(!channel.accepts(&v("4.2.1"), &v("4.2.1")));
            assert!(!channel.accepts(&v("4.3.0-beta.1"), &v("4.2.1")));
        }
        // A beta user is moved onto the final release.
        assert!(UpdateChannel::Beta.accepts(&v("4.3.0-beta.2"), &v("4.3.0")));
        assert!(UpdateChannel::Stable.accepts(&v("4.3.0-beta.2"), &v("4.3.0")));
    }
}
