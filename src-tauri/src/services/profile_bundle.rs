//! 项目 Profile 的可分享包（FEAT-07）
//!
//! 导出：把项目快照及其引用的供应商 / MCP 服务器 / Prompt / Skill 来源打包成一个
//! JSON 文件，**去掉所有密钥**（API Key、Token、密码等），可直接发给同事。
//! 导入：只新增本机缺少的条目（同 id 已存在则沿用本机版本），新建一个项目，
//! 并返回需要补填密钥的供应商列表与需手动安装的 Skill。
//!
//! 导入不会写任何 live 配置：被导入的 MCP 服务器初始对所有应用关闭，
//! 用户应用该项目时才按快照启用。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app_config::{AppType, McpApps};
use crate::database::Profile;
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::profile::{ProfilePayload, ProfileScope};
use crate::store::AppState;

pub const BUNDLE_FORMAT: &str = "cc-switch-profile-bundle";
pub const BUNDLE_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileBundle {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub payload: ProfilePayload,
    #[serde(default)]
    pub providers: Vec<BundleProvider>,
    #[serde(default)]
    pub mcp_servers: Vec<crate::app_config::McpServer>,
    #[serde(default)]
    pub prompts: Vec<BundlePrompt>,
    #[serde(default)]
    pub skills: Vec<BundleSkill>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BundleProvider {
    pub app: String,
    pub provider: Provider,
    /// 被清空的密钥字段（JSON 指针），导入方需补填
    #[serde(default)]
    pub stripped: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BundlePrompt {
    pub app: String,
    pub prompt: crate::prompt::Prompt,
}

/// Skill 只记录来源，不打包文件内容
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BundleSkill {
    pub id: String,
    pub name: String,
    pub directory: String,
    #[serde(default)]
    pub repo_owner: Option<String>,
    #[serde(default)]
    pub repo_name: Option<String>,
    #[serde(default)]
    pub repo_branch: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MissingSecrets {
    pub app: String,
    pub provider_id: String,
    pub provider_name: String,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BundleImportResult {
    pub profile_id: String,
    pub profile_name: String,
    pub providers_added: usize,
    pub mcp_added: usize,
    pub prompts_added: usize,
    /// 新增且被去除了密钥的供应商：需要在编辑页补填
    pub missing_secrets: Vec<MissingSecrets>,
    /// 本机未安装的 Skill（需从仓库安装）
    pub skills_to_install: Vec<BundleSkill>,
}

/// 字段名看起来像密钥？（大小写不敏感）
///
/// `env_key` / `*_env_key` 是「环境变量名」而不是密钥本身（如 Grok 的
/// `env_key = "XAI_API_KEY"`），不清空。
fn is_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    if lower == "env_key" || lower.ends_with("_env_key") || lower.ends_with("envkey") {
        return false;
    }
    const MARKERS: &[&str] = &[
        "key",
        "token",
        "secret",
        "password",
        "passwd",
        "credential",
        "authorization",
        "cookie",
    ];
    MARKERS.iter().any(|m| lower.contains(m))
}

/// 递归清空密钥字段，返回被清空的 JSON 指针；其余字符串再过一遍
/// 通用密钥正则（覆盖 TOML 字符串、URL 查询参数里内嵌的密钥）。
pub fn strip_secrets(value: &mut Value) -> Vec<String> {
    fn walk(value: &mut Value, path: &mut String, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, child) in map.iter_mut() {
                    let len = path.len();
                    path.push('/');
                    path.push_str(&key.replace('~', "~0").replace('/', "~1"));
                    match child {
                        Value::String(s) if is_secret_key(key) && !s.trim().is_empty() => {
                            s.clear();
                            out.push(path.clone());
                        }
                        _ => walk(child, path, out),
                    }
                    path.truncate(len);
                }
            }
            Value::Array(items) => {
                for (index, child) in items.iter_mut().enumerate() {
                    let len = path.len();
                    path.push('/');
                    path.push_str(&index.to_string());
                    walk(child, path, out);
                    path.truncate(len);
                }
            }
            Value::String(s) => {
                let redacted = crate::session_manager::redact::redact_secrets(s);
                if redacted != *s {
                    *s = redacted;
                    out.push(path.clone());
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(value, &mut String::new(), &mut out);
    out
}

fn strip_provider(provider: &Provider) -> Result<(Provider, Vec<String>), AppError> {
    let mut value = serde_json::to_value(provider).map_err(|e| AppError::Message(e.to_string()))?;
    let stripped = strip_secrets(&mut value);
    let provider: Provider =
        serde_json::from_value(value).map_err(|e| AppError::Message(e.to_string()))?;
    Ok((provider, stripped))
}

/// 把项目打包为去密钥的分享包
pub fn export_bundle(state: &AppState, profile_id: &str) -> Result<ProfileBundle, AppError> {
    let profile = state
        .db
        .get_profile(profile_id)?
        .ok_or_else(|| AppError::InvalidInput(format!("Profile not found: {profile_id}")))?;
    let payload: ProfilePayload = serde_json::from_str(&profile.payload)
        .map_err(|e| AppError::Config(format!("解析 profile payload 失败: {e}")))?;

    let mut providers = Vec::new();
    let mut prompts = Vec::new();
    let mut mcp_ids = std::collections::BTreeSet::new();
    let mut skill_ids = std::collections::BTreeSet::new();

    for scope in ProfileScope::ALL {
        for app in scope.apps() {
            let app_str = app.as_str();
            if let Some(Some(provider_id)) = payload.providers.get(app) {
                if let Some(provider) = state.db.get_provider_by_id(provider_id, app_str)? {
                    let (provider, stripped) = strip_provider(&provider)?;
                    providers.push(BundleProvider {
                        app: app_str.to_string(),
                        provider,
                        stripped,
                    });
                }
            }
            if let Some(Some(prompt_id)) = payload.prompts.get(app) {
                if let Some(prompt) = state.db.get_prompts(app_str)?.get(prompt_id) {
                    let mut prompt = prompt.clone();
                    prompt.enabled = false;
                    prompts.push(BundlePrompt {
                        app: app_str.to_string(),
                        prompt,
                    });
                }
            }
            if let Some(Some(ids)) = payload.mcp.get(app) {
                mcp_ids.extend(ids.iter().cloned());
            }
            if let Some(Some(ids)) = payload.skills.get(app) {
                skill_ids.extend(ids.iter().cloned());
            }
        }
    }

    let all_mcp = state.db.get_all_mcp_servers()?;
    let mcp_servers = mcp_ids
        .iter()
        .filter_map(|id| all_mcp.get(id))
        .map(|server| {
            let mut server = server.clone();
            strip_secrets(&mut server.server);
            server.apps = McpApps::default();
            server
        })
        .collect();

    let all_skills = state.db.get_all_installed_skills()?;
    let skills = skill_ids
        .iter()
        .filter_map(|id| all_skills.get(id))
        .map(|skill| BundleSkill {
            id: skill.id.clone(),
            name: skill.name.clone(),
            directory: skill.directory.clone(),
            repo_owner: skill.repo_owner.clone(),
            repo_name: skill.repo_name.clone(),
            repo_branch: skill.repo_branch.clone(),
        })
        .collect();

    Ok(ProfileBundle {
        format: BUNDLE_FORMAT.to_string(),
        version: BUNDLE_VERSION,
        name: profile.name,
        payload,
        providers,
        mcp_servers,
        prompts,
        skills,
    })
}

/// 导入分享包：只新增缺失条目，新建项目
pub fn import_bundle(
    state: &AppState,
    bundle: ProfileBundle,
) -> Result<BundleImportResult, AppError> {
    if bundle.format != BUNDLE_FORMAT {
        return Err(AppError::InvalidInput(
            "Not a CC Switch profile bundle".to_string(),
        ));
    }
    if bundle.version > BUNDLE_VERSION {
        return Err(AppError::InvalidInput(format!(
            "Profile bundle version {} is newer than supported ({BUNDLE_VERSION})",
            bundle.version
        )));
    }

    let mut providers_added = 0;
    let mut missing_secrets = Vec::new();
    for entry in &bundle.providers {
        let app: AppType = entry
            .app
            .parse()
            .map_err(|_| AppError::InvalidInput(format!("Unknown app: {}", entry.app)))?;
        if ProfileScope::for_app(&app).is_none() {
            continue;
        }
        if state
            .db
            .get_provider_by_id(&entry.provider.id, app.as_str())?
            .is_some()
        {
            continue;
        }
        let mut provider = entry.provider.clone();
        provider.in_failover_queue = false;
        state.db.save_provider(app.as_str(), &provider)?;
        providers_added += 1;
        if !entry.stripped.is_empty() {
            missing_secrets.push(MissingSecrets {
                app: entry.app.clone(),
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                fields: entry.stripped.clone(),
            });
        }
    }

    let existing_mcp = state.db.get_all_mcp_servers()?;
    let mut mcp_added = 0;
    for server in &bundle.mcp_servers {
        if existing_mcp.contains_key(&server.id) {
            continue;
        }
        let mut server = server.clone();
        server.apps = McpApps::default();
        state.db.save_mcp_server(&server)?;
        mcp_added += 1;
    }

    let mut prompts_added = 0;
    for entry in &bundle.prompts {
        if state
            .db
            .get_prompts(&entry.app)?
            .contains_key(&entry.prompt.id)
        {
            continue;
        }
        let mut prompt = entry.prompt.clone();
        prompt.enabled = false;
        state.db.save_prompt(&entry.app, &prompt)?;
        prompts_added += 1;
    }

    let installed = state.db.get_all_installed_skills()?;
    let skills_to_install = bundle
        .skills
        .iter()
        .filter(|skill| !installed.contains_key(&skill.id))
        .cloned()
        .collect();

    // 项目名去重：已存在同名项目时追加后缀
    let existing_names: std::collections::HashSet<String> = state
        .db
        .get_all_profiles()?
        .into_iter()
        .map(|p| p.name)
        .collect();
    let mut name = bundle.name.trim().to_string();
    if name.is_empty() {
        name = "Imported profile".to_string();
    }
    if existing_names.contains(&name) {
        let base = name.clone();
        let mut n = 2;
        while existing_names.contains(&format!("{base} ({n})")) {
            n += 1;
        }
        name = format!("{base} ({n})");
    }

    let now = chrono::Utc::now().timestamp_millis();
    let profile = Profile {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.clone(),
        payload: serde_json::to_string(&bundle.payload)
            .map_err(|e| AppError::Message(e.to_string()))?,
        sort_order: None,
        created_at: Some(now),
        updated_at: Some(now),
    };
    state.db.save_profile(&profile)?;

    Ok(BundleImportResult {
        profile_id: profile.id,
        profile_name: name,
        providers_added,
        mcp_added,
        prompts_added,
        missing_secrets,
        skills_to_install,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strip_secrets_clears_secret_fields_but_keeps_env_var_names() {
        let mut value = json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "sk-ant-abcdefghijklmnopqrstuvwxyz",
                "ANTHROPIC_BASE_URL": "https://api.example.com"
            },
            "auth": { "OPENAI_API_KEY": "sk-live" },
            "model": { "grok": { "env_key": "XAI_API_KEY", "base_url": "https://x.ai" } },
            "config": "model = \"gpt-5\"\nurl = \"https://h.example/v1?api_key=abcdef123456\""
        });
        let stripped = strip_secrets(&mut value);
        assert_eq!(value["env"]["ANTHROPIC_AUTH_TOKEN"], "");
        assert_eq!(
            value["env"]["ANTHROPIC_BASE_URL"],
            "https://api.example.com"
        );
        assert_eq!(value["auth"]["OPENAI_API_KEY"], "");
        assert_eq!(value["model"]["grok"]["env_key"], "XAI_API_KEY");
        assert!(!value["config"].as_str().unwrap().contains("abcdef123456"));
        assert!(stripped.contains(&"/env/ANTHROPIC_AUTH_TOKEN".to_string()));
        assert!(stripped.contains(&"/auth/OPENAI_API_KEY".to_string()));
    }

    #[test]
    fn bundle_round_trips_through_json() {
        let bundle = ProfileBundle {
            format: BUNDLE_FORMAT.into(),
            version: BUNDLE_VERSION,
            name: "Work".into(),
            payload: ProfilePayload::default(),
            providers: vec![],
            mcp_servers: vec![],
            prompts: vec![],
            skills: vec![],
        };
        let json = serde_json::to_string(&bundle).unwrap();
        let back: ProfileBundle = serde_json::from_str(&json).unwrap();
        assert_eq!(back.name, "Work");
        assert_eq!(back.format, BUNDLE_FORMAT);
    }
}
