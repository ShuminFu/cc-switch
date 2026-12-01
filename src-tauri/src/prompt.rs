use serde::{Deserialize, Serialize};

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Prompt {
    pub id: String,
    pub name: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub description: Option<String>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(rename = "createdAt", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(rename = "createdAt", type = "number", optional))]
    pub created_at: Option<i64>,
    #[serde(rename = "updatedAt", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(rename = "updatedAt", type = "number", optional))]
    pub updated_at: Option<i64>,
    /// AG-13: position among the app's composed prompts (lower first).
    #[serde(rename = "sortIndex", default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(rename = "sortIndex", type = "number", optional))]
    pub sort_index: Option<i64>,
    /// AG-14: other apps this prompt is also written to.
    #[serde(
        rename = "targetApps",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(test, ts(rename = "targetApps", optional))]
    pub target_apps: Option<Vec<String>>,
    /// CA-13: render `{{variables}}` when writing the prompt file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub templated: bool,
    /// AG-14: set in listings when the prompt belongs to another app and is
    /// shared with this one (not stored).
    #[serde(rename = "ownerApp", default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(rename = "ownerApp", optional))]
    pub owner_app: Option<String>,
}

impl Prompt {
    /// Apps whose prompt file this prompt is written to, starting with `own`.
    pub fn apps(&self, own: &str) -> Vec<String> {
        let mut apps = vec![own.to_string()];
        for app in self.target_apps.iter().flatten() {
            if !apps.contains(app) {
                apps.push(app.clone());
            }
        }
        apps
    }

    pub fn is_shared(&self) -> bool {
        self.target_apps.as_ref().is_some_and(|t| !t.is_empty())
    }
}
