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

/// Entries of the form `settings:<key prefix>` in a skip / preserve list stand
/// for the rows of the `settings` table whose key starts with that prefix,
/// rather than a whole table.
pub(crate) const SETTINGS_ROWS: &str = "settings:";

/// Tables (and `settings:` key prefixes) owned by a category. Unknown ids own
/// nothing.
///
/// Settings rows that belong to a category follow it, so turning a category off
/// also stops its settings from being uploaded or overwritten: universal
/// providers and the per-app common config snippets (providers), the shared
/// MCP secret names (mcp), the skill auto-update switch (skills) and the
/// routing strategies and proxy feature configs (proxy).
pub(crate) fn category_tables(category: &str) -> &'static [&'static str] {
    match category {
        CATEGORY_PROVIDERS => &[
            "providers",
            "provider_endpoints",
            "settings:universal_providers",
            "settings:common_config_",
        ],
        CATEGORY_MCP => &["mcp_servers", "settings:mcp_shared_secret_names"],
        CATEGORY_PROMPTS => &["prompts"],
        CATEGORY_SKILLS => &["skills", "skill_repos", "settings:skill_auto_check_updates"],
        CATEGORY_PROFILES => &["profiles"],
        CATEGORY_PROXY => &[
            "proxy_config",
            "settings:routing_strategy_",
            "settings:rectifier_config",
            "settings:optimizer_config",
            "settings:copilot_optimizer_config",
            "settings:health_probe_config",
        ],
        _ => &[],
    }
}

/// Split a skip / preserve list into whole tables and `settings` key prefixes.
pub(crate) fn split_tables_and_setting_prefixes<'a>(
    entries: &[&'a str],
) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut tables = Vec::new();
    let mut prefixes = Vec::new();
    for entry in entries {
        match entry.strip_prefix(SETTINGS_ROWS) {
            Some(prefix) => prefixes.push(prefix),
            None => tables.push(*entry),
        }
    }
    (tables, prefixes)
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
        let (tables, prefixes) = split_tables_and_setting_prefixes(&c.export_skip_tables());
        assert_eq!(tables, vec!["mcp_servers", "proxy_config"]);
        assert!(prefixes.contains(&"mcp_shared_secret_names"));
        assert!(prefixes.contains(&"routing_strategy_"));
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
            vec!["mcp_servers", "settings:mcp_shared_secret_names", "prompts"]
        );
        // Full remote snapshot: only our own exclusions are preserved
        let applied_full = applied_categories(&local, None);
        assert_eq!(import_preserve_tables(&applied_full), vec!["prompts"]);
    }
}
