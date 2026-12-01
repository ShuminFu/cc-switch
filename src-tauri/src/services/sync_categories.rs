//! Selective sync (SYNC-F2).
//!
//! Each category maps to the tables it owns. A category that is turned off is
//! added to the export skip list (its rows are not uploaded) and, on import,
//! to the preserve list (this device's rows are kept). A snapshot that leaves
//! categories out records the ones it does include in `manifest.categories`,
//! so a device that syncs everything still keeps its own rows for the missing
//! categories instead of wiping them.

use serde::{Deserialize, Serialize};

/// Category ids as stored in `manifest.categories`.
pub(crate) const CATEGORY_PROVIDERS: &str = "providers";
pub(crate) const CATEGORY_MCP: &str = "mcp";
pub(crate) const CATEGORY_PROMPTS: &str = "prompts";
pub(crate) const CATEGORY_SKILLS: &str = "skills";
pub(crate) const CATEGORY_PROFILES: &str = "profiles";
pub(crate) const CATEGORY_PROXY: &str = "proxy";

/// Config categories in a fixed order.
pub(crate) const ALL_CATEGORIES: &[&str] = &[
    CATEGORY_PROVIDERS,
    CATEGORY_MCP,
    CATEGORY_PROMPTS,
    CATEGORY_SKILLS,
    CATEGORY_PROFILES,
    CATEGORY_PROXY,
];

/// Tables owned by a category. Unknown ids own nothing.
pub(crate) fn category_tables(category: &str) -> &'static [&'static str] {
    match category {
        CATEGORY_PROVIDERS => &["providers", "provider_endpoints"],
        CATEGORY_MCP => &["mcp_servers"],
        CATEGORY_PROMPTS => &["prompts"],
        CATEGORY_SKILLS => &["skills", "skill_repos"],
        CATEGORY_PROFILES => &["profiles"],
        CATEGORY_PROXY => &["proxy_config"],
        _ => &[],
    }
}

fn yes() -> bool {
    true
}

/// Which categories this device uploads and accepts (device-local setting).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncCategories {
    #[serde(default = "yes")]
    pub providers: bool,
    #[serde(default = "yes")]
    pub mcp: bool,
    #[serde(default = "yes")]
    pub prompts: bool,
    #[serde(default = "yes")]
    pub skills: bool,
    #[serde(default = "yes")]
    pub profiles: bool,
    #[serde(default = "yes")]
    pub proxy: bool,
    /// Share this device's daily usage totals with other devices (SYNC-F4).
    /// Off by default; independent of the config categories above.
    #[serde(default)]
    pub usage: bool,
}

impl Default for SyncCategories {
    fn default() -> Self {
        Self {
            providers: true,
            mcp: true,
            prompts: true,
            skills: true,
            profiles: true,
            proxy: true,
            usage: false,
        }
    }
}

impl SyncCategories {
    pub(crate) fn includes(&self, category: &str) -> bool {
        match category {
            CATEGORY_PROVIDERS => self.providers,
            CATEGORY_MCP => self.mcp,
            CATEGORY_PROMPTS => self.prompts,
            CATEGORY_SKILLS => self.skills,
            CATEGORY_PROFILES => self.profiles,
            CATEGORY_PROXY => self.proxy,
            _ => false,
        }
    }

    /// Config categories this device syncs, in [`ALL_CATEGORIES`] order.
    pub(crate) fn included(&self) -> Vec<&'static str> {
        ALL_CATEGORIES
            .iter()
            .copied()
            .filter(|c| self.includes(c))
            .collect()
    }

    pub(crate) fn is_full(&self) -> bool {
        ALL_CATEGORIES.iter().all(|c| self.includes(c))
    }

    /// Tables not exported because their category is off.
    pub(crate) fn export_skip_tables(&self) -> Vec<&'static str> {
        ALL_CATEGORIES
            .iter()
            .filter(|c| !self.includes(c))
            .flat_map(|c| category_tables(c).iter().copied())
            .collect()
    }

    /// The value written to `manifest.categories`: None for a full snapshot
    /// (identical to what older versions upload).
    pub(crate) fn manifest_value(&self) -> Option<Vec<String>> {
        (!self.is_full()).then(|| self.included().into_iter().map(String::from).collect())
    }
}

/// Categories that a downloaded snapshot may overwrite locally: enabled here
/// *and* contained in the snapshot (`None` = full snapshot).
pub(crate) fn applied_categories(
    local: &SyncCategories,
    remote: Option<&[String]>,
) -> Vec<&'static str> {
    local
        .included()
        .into_iter()
        .filter(|c| remote.is_none_or(|list| list.iter().any(|r| r == c)))
        .collect()
}

/// Tables to keep from this device on import: those of every category that
/// is not applied.
pub(crate) fn import_preserve_tables(applied: &[&str]) -> Vec<&'static str> {
    ALL_CATEGORIES
        .iter()
        .filter(|c| !applied.contains(c))
        .flat_map(|c| category_tables(c).iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_sync_everything_but_usage() {
        let c = SyncCategories::default();
        assert!(c.is_full());
        assert!(!c.usage);
        assert_eq!(c.manifest_value(), None);
        assert!(c.export_skip_tables().is_empty());
        // Missing fields in settings.json deserialize to "on"
        let parsed: SyncCategories = serde_json::from_str(r#"{"mcp":false}"#).unwrap();
        assert!(parsed.providers && !parsed.mcp && !parsed.usage);
    }

    #[test]
    fn excluded_categories_are_skipped_and_recorded() {
        let c = SyncCategories {
            mcp: false,
            proxy: false,
            ..SyncCategories::default()
        };
        assert_eq!(c.export_skip_tables(), vec!["mcp_servers", "proxy_config"]);
        assert_eq!(
            c.manifest_value().unwrap(),
            vec!["providers", "prompts", "skills", "profiles"]
        );
    }

    #[test]
    fn import_keeps_local_rows_for_categories_missing_on_either_side() {
        let local = SyncCategories {
            prompts: false,
            ..SyncCategories::default()
        };
        // Remote left out MCP; we left out prompts → both are preserved locally
        let remote = vec![
            "providers".to_string(),
            "prompts".to_string(),
            "skills".to_string(),
            "profiles".to_string(),
            "proxy".to_string(),
        ];
        let applied = applied_categories(&local, Some(&remote));
        assert_eq!(applied, vec!["providers", "skills", "profiles", "proxy"]);
        assert_eq!(
            import_preserve_tables(&applied),
            vec!["mcp_servers", "prompts"]
        );
        // Full remote snapshot: only our own exclusions are preserved
        let applied_full = applied_categories(&local, None);
        assert_eq!(import_preserve_tables(&applied_full), vec!["prompts"]);
    }
}
