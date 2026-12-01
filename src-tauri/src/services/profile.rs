//! 项目 Profile 编排服务
//!
//! Profile 是**全应用共享的项目实体**（用户拥有的项目就那几个），payload
//! 按 app 分槽存配置快照（供应商 / MCP / Skills / Prompt）。快照与应用
//! 均**按分组（scope）操作**：Claude Code 与 Codex 的工作目录往往不同
//! （各在各的项目里），因此各组独立指向自己的当前项目、只拍/只应用组内
//! 槽位，互不牵连；重命名/删除作用于共享实体本身。
//! 应用（apply）时复用现有切换原语批量落地：
//! - 供应商：`ProviderService::switch`（内建代理接管热切换与接管下禁切官方）
//! - MCP：`McpService::toggle_app`（改标志 + 单 server 物化）
//! - Skills：`SkillService::toggle_app`（改标志 + 单 skill 物化）
//! - Prompt：`PromptService::enable_prompt`（互斥激活 + 原子写 live）
//!
//! apply 为 best-effort：单项失败收集为 warning 继续，不整体回滚。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::app_config::AppType;
use crate::database::Profile;
use crate::error::AppError;
use crate::services::{McpService, PromptService, ProviderService, SkillService};
use crate::store::AppState;

/// Profile 操作的应用分组：项目实体全应用共享，但快照/应用/当前指针按组进行。
///
/// Claude Code 与 Claude Desktop 的供应商在 cc-switch 中是独立切换的，
/// 因此各自拥有独立的项目分组。两者 live 文件零交集
///（`~/.claude` / `Application Support/Claude-3p`），分组切换互不干扰。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileScope {
    Claude,
    #[serde(rename = "claude-desktop")]
    ClaudeDesktop,
    Codex,
    /// FEAT-06：Gemini CLI 与 Grok Build 同为「单一当前供应商」模式，可直接纳入
    Gemini,
    #[serde(rename = "grokbuild")]
    GrokBuild,
    /// FEAT-06：累加模式应用（多个供应商同时写在 live 配置里），快照记录
    /// 「哪些供应商在 live 配置中」而不是单一当前供应商
    #[serde(rename = "opencode")]
    OpenCode,
    #[serde(rename = "openclaw")]
    OpenClaw,
    Hermes,
}

impl ProfileScope {
    /// 全部分组（扩展新分组时同步扩展 apps/for_app 与前端 scope.ts 镜像）
    pub const ALL: [ProfileScope; 8] = [
        ProfileScope::Claude,
        ProfileScope::ClaudeDesktop,
        ProfileScope::Codex,
        ProfileScope::Gemini,
        ProfileScope::GrokBuild,
        ProfileScope::OpenCode,
        ProfileScope::OpenClaw,
        ProfileScope::Hermes,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            ProfileScope::Claude => "claude",
            ProfileScope::ClaudeDesktop => "claude-desktop",
            ProfileScope::Codex => "codex",
            ProfileScope::Gemini => "gemini",
            ProfileScope::GrokBuild => "grokbuild",
            ProfileScope::OpenCode => "opencode",
            ProfileScope::OpenClaw => "openclaw",
            ProfileScope::Hermes => "hermes",
        }
    }

    pub fn parse(value: &str) -> Result<Self, AppError> {
        match value {
            "claude" => Ok(ProfileScope::Claude),
            "claude-desktop" => Ok(ProfileScope::ClaudeDesktop),
            "codex" => Ok(ProfileScope::Codex),
            "gemini" => Ok(ProfileScope::Gemini),
            "grokbuild" => Ok(ProfileScope::GrokBuild),
            "opencode" => Ok(ProfileScope::OpenCode),
            "openclaw" => Ok(ProfileScope::OpenClaw),
            "hermes" => Ok(ProfileScope::Hermes),
            other => Err(AppError::InvalidInput(format!(
                "Unknown profile scope: {other}"
            ))),
        }
    }

    /// 组内受管应用（快照与 apply 只作用于这些 app 的槽位）
    pub fn apps(&self) -> &'static [AppType] {
        match self {
            ProfileScope::Claude => &[AppType::Claude],
            ProfileScope::ClaudeDesktop => &[AppType::ClaudeDesktop],
            ProfileScope::Codex => &[AppType::Codex],
            ProfileScope::Gemini => &[AppType::Gemini],
            ProfileScope::GrokBuild => &[AppType::GrokBuild],
            ProfileScope::OpenCode => &[AppType::OpenCode],
            ProfileScope::OpenClaw => &[AppType::OpenClaw],
            ProfileScope::Hermes => &[AppType::Hermes],
        }
    }

    /// 应用页 → 所属分组（Profile 不支持的应用返回 None）
    pub fn for_app(app: &AppType) -> Option<Self> {
        match app {
            AppType::Claude => Some(ProfileScope::Claude),
            AppType::ClaudeDesktop => Some(ProfileScope::ClaudeDesktop),
            AppType::Codex => Some(ProfileScope::Codex),
            AppType::Gemini => Some(ProfileScope::Gemini),
            AppType::GrokBuild => Some(ProfileScope::GrokBuild),
            AppType::OpenCode => Some(ProfileScope::OpenCode),
            AppType::OpenClaw => Some(ProfileScope::OpenClaw),
            AppType::Hermes => Some(ProfileScope::Hermes),
        }
    }
}

/// 按 app 分槽的载荷容器；字段名与 AppType 的 serde 形式一致
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct PerApp<T> {
    pub claude: T,
    #[serde(rename = "claude-desktop")]
    pub claude_desktop: T,
    pub codex: T,
    pub gemini: T,
    pub grokbuild: T,
    pub opencode: T,
    pub openclaw: T,
    pub hermes: T,
}

impl<T> PerApp<T> {
    pub fn get(&self, app: &AppType) -> Option<&T> {
        match app {
            AppType::Claude => Some(&self.claude),
            AppType::ClaudeDesktop => Some(&self.claude_desktop),
            AppType::Codex => Some(&self.codex),
            AppType::Gemini => Some(&self.gemini),
            AppType::GrokBuild => Some(&self.grokbuild),
            AppType::OpenCode => Some(&self.opencode),
            AppType::OpenClaw => Some(&self.openclaw),
            AppType::Hermes => Some(&self.hermes),
        }
    }

    pub fn get_mut(&mut self, app: &AppType) -> Option<&mut T> {
        match app {
            AppType::Claude => Some(&mut self.claude),
            AppType::ClaudeDesktop => Some(&mut self.claude_desktop),
            AppType::Codex => Some(&mut self.codex),
            AppType::Gemini => Some(&mut self.gemini),
            AppType::GrokBuild => Some(&mut self.grokbuild),
            AppType::OpenCode => Some(&mut self.opencode),
            AppType::OpenClaw => Some(&mut self.openclaw),
            AppType::Hermes => Some(&mut self.hermes),
        }
    }
}

/// Profile 的 JSON 快照结构（与前端 TS 类型严格对应）
///
/// 所有槽位都是 Option：None = 该侧从未拍过快照（应用时不动），
/// 与"拍到的就是空集/无激活项"（Some(空)，应用时清空启用）严格区分——
/// 在 Codex 页选中一个只在 Claude 页建过的项目不能误清 Codex 的启用状态。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct ProfilePayload {
    /// 每 app 的当前供应商 id
    pub providers: PerApp<Option<String>>,
    /// 每 app 启用的 MCP server id 集合
    pub mcp: PerApp<Option<Vec<String>>>,
    /// 每 app 启用的 Skill id 集合
    pub skills: PerApp<Option<Vec<String>>>,
    /// 每 app 激活的 prompt id
    pub prompts: PerApp<Option<String>>,
    /// 每 app 的 prompt 槽位是否拍过快照（PROF-02）。
    ///
    /// `prompts` 的 None 既可能是"没拍过"也可能是"拍到时没有激活的 prompt"；
    /// 该标记为 true 且 prompt 为 None 时，应用项目会关闭当前激活的 prompt。
    /// 旧载荷没有此字段（默认 false），行为保持不变。
    #[serde(default, rename = "promptsCaptured")]
    pub prompts_captured: PerApp<bool>,
    /// 累加模式应用：live 配置中启用的供应商 id 集合（FEAT-06）。
    /// None = 未拍过；只管理数据库中存在的供应商，live 里的手写条目不动。
    #[serde(default, rename = "liveProviders")]
    pub live_providers: PerApp<Option<Vec<String>>>,
}

impl ProfilePayload {
    /// 用另一份快照覆盖本载荷中某分组的槽位，其余分组原样保留
    /// （"以当前状态更新"只更新发起页所属分组，避免把别的应用
    /// 正处于其他项目的状态串进来）
    pub fn merge_scope_from(&mut self, other: &ProfilePayload, scope: ProfileScope) {
        for app in scope.apps() {
            if let (Some(dst), Some(src)) = (self.providers.get_mut(app), other.providers.get(app))
            {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (self.mcp.get_mut(app), other.mcp.get(app)) {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (self.skills.get_mut(app), other.skills.get(app)) {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (self.prompts.get_mut(app), other.prompts.get(app)) {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (
                self.prompts_captured.get_mut(app),
                other.prompts_captured.get(app),
            ) {
                *dst = *src;
            }
            if let (Some(dst), Some(src)) = (
                self.live_providers.get_mut(app),
                other.live_providers.get(app),
            ) {
                *dst = src.clone();
            }
        }
    }

    /// 某分组是否拍过快照（任一槽位非 None 即视为拍过）
    pub fn scope_captured(&self, scope: ProfileScope) -> bool {
        scope.apps().iter().any(|app| {
            self.providers.get(app).is_some_and(|s| s.is_some())
                || self.mcp.get(app).is_some_and(|s| s.is_some())
                || self.skills.get(app).is_some_and(|s| s.is_some())
                || self.prompts.get(app).is_some_and(|s| s.is_some())
                || self.prompts_captured.get(app).copied().unwrap_or(false)
                || self.live_providers.get(app).is_some_and(|s| s.is_some())
        })
    }
}

/// 比较已存快照与当前状态，返回已偏离的槽位（PROF-03），形如 `claude.mcp`。
///
/// 只比较快照里拍过的槽位（Some）；集合按无序比较。
pub fn diff_payload_scope(
    stored: &ProfilePayload,
    current: &ProfilePayload,
    scope: ProfileScope,
) -> Vec<String> {
    fn same_set(a: &[String], b: &[String]) -> bool {
        let a: HashSet<&str> = a.iter().map(String::as_str).collect();
        let b: HashSet<&str> = b.iter().map(String::as_str).collect();
        a == b
    }
    let mut changed = Vec::new();
    for app in scope.apps() {
        let name = app.as_str();
        if let (Some(Some(want)), Some(have)) =
            (stored.providers.get(app), current.providers.get(app))
        {
            if have.as_deref() != Some(want.as_str()) {
                changed.push(format!("{name}.provider"));
            }
        }
        if let (Some(Some(want)), Some(Some(have))) = (stored.mcp.get(app), current.mcp.get(app)) {
            if !same_set(want, have) {
                changed.push(format!("{name}.mcp"));
            }
        }
        if let (Some(Some(want)), Some(Some(have))) =
            (stored.skills.get(app), current.skills.get(app))
        {
            if !same_set(want, have) {
                changed.push(format!("{name}.skills"));
            }
        }
        if let (Some(Some(want)), Some(Some(have))) = (
            stored.live_providers.get(app),
            current.live_providers.get(app),
        ) {
            if !same_set(want, have) {
                changed.push(format!("{name}.providers"));
            }
        }
        let prompt_captured = stored.prompts_captured.get(app).copied().unwrap_or(false);
        if let (Some(want), Some(have)) = (stored.prompts.get(app), current.prompts.get(app)) {
            if (want.is_some() || prompt_captured) && want != have {
                changed.push(format!("{name}.prompt"));
            }
        }
    }
    changed
}

/// 累加模式应用 live 配置中、且由数据库管理的供应商 id（排序后返回）。
/// OMO / OMO Slim 不在 live 供应商列表里，由各自的激活机制管理，这里不包含。
fn managed_live_provider_ids(state: &AppState, app: &AppType) -> Result<Vec<String>, AppError> {
    let live: HashSet<String> = match app {
        AppType::OpenCode => crate::opencode_config::get_providers()
            .map(|p| p.keys().cloned().collect())
            .unwrap_or_default(),
        AppType::OpenClaw => crate::openclaw_config::get_providers()
            .map(|p| p.keys().cloned().collect())
            .unwrap_or_default(),
        AppType::Hermes => crate::hermes_config::get_providers()
            .map(|p| p.keys().cloned().collect())
            .unwrap_or_default(),
        _ => HashSet::new(),
    };
    let mut ids: Vec<String> = state
        .db
        .get_all_providers(app.as_str())?
        .keys()
        .filter(|id| live.contains(*id))
        .cloned()
        .collect();
    ids.sort();
    Ok(ids)
}

/// 把累加模式应用的 live 供应商集合调整为 `target_ids`：缺的加入、多的移出；
/// 只动数据库中存在的非 OMO 供应商。返回警告（失败不中断其余条目）。
fn apply_live_provider_set(state: &AppState, app: &AppType, target_ids: &[String]) -> Vec<String> {
    let app_str = app.as_str();
    let mut warnings = Vec::new();
    let providers = match state.db.get_all_providers(app_str) {
        Ok(p) => p,
        Err(e) => {
            warnings.push(format!("[{app_str}] read providers failed: {e}"));
            return warnings;
        }
    };
    let current: HashSet<String> = match managed_live_provider_ids(state, app) {
        Ok(ids) => ids.into_iter().collect(),
        Err(e) => {
            warnings.push(format!("[{app_str}] read live config failed: {e}"));
            return warnings;
        }
    };
    let target: HashSet<&str> = target_ids.iter().map(String::as_str).collect();
    for id in target_ids {
        if !providers.contains_key(id) {
            warnings.push(format!(
                "[{app_str}] provider '{id}' no longer exists, skipped"
            ));
        }
    }
    for (id, provider) in providers.iter() {
        if matches!(provider.category.as_deref(), Some("omo") | Some("omo-slim")) {
            continue;
        }
        let want = target.contains(id.as_str());
        let have = current.contains(id);
        let result = match (want, have) {
            (true, false) => ProviderService::add_to_live_config(state, app.clone(), id),
            (false, true) => ProviderService::remove_from_live_config(state, app.clone(), id),
            _ => Ok(()),
        };
        if let Err(e) = result {
            warnings.push(format!(
                "[{app_str}] {} provider '{id}' failed: {e}",
                if want { "add" } else { "remove" }
            ));
        }
    }
    warnings
}

/// 计算从当前启用状态到目标集合的最小 toggle 集
///
/// 返回 (需要执行的 (id, enabled) 列表, payload 中已不存在于 DB 的悬空 id 列表)
fn plan_toggles(
    current: &[(String, bool)],
    target_ids: &[String],
) -> (Vec<(String, bool)>, Vec<String>) {
    let existing: HashSet<&str> = current.iter().map(|(id, _)| id.as_str()).collect();
    let target: HashSet<&str> = target_ids.iter().map(|s| s.as_str()).collect();

    let toggles = current
        .iter()
        .filter(|(id, enabled)| target.contains(id.as_str()) != *enabled)
        .map(|(id, enabled)| (id.clone(), !enabled))
        .collect();

    let dangling = target_ids
        .iter()
        .filter(|id| !existing.contains(id.as_str()))
        .cloned()
        .collect();

    (toggles, dangling)
}

pub struct ProfileService;

impl ProfileService {
    /// 抓取分组内应用的当前配置状态生成快照（组外槽位保持默认值）
    pub fn snapshot_current(
        state: &AppState,
        scope: ProfileScope,
    ) -> Result<ProfilePayload, AppError> {
        let mut payload = ProfilePayload::default();
        let mcp_servers = state.db.get_all_mcp_servers()?;
        let skills = state.db.get_all_installed_skills()?;

        for app in scope.apps().iter() {
            let caps = app.capabilities();
            if app.is_additive_mode() {
                if let Some(slot) = payload.live_providers.get_mut(app) {
                    *slot = Some(managed_live_provider_ids(state, app)?);
                }
            } else if let Some(slot) = payload.providers.get_mut(app) {
                *slot = crate::settings::get_effective_current_provider(&state.db, app)?;
            }
            if !caps.mcp {
                // 不支持的能力不拍快照（None = 应用时不动）
            } else if let Some(slot) = payload.mcp.get_mut(app) {
                *slot = Some(
                    mcp_servers
                        .values()
                        .filter(|s| s.apps.is_enabled_for(app))
                        .map(|s| s.id.clone())
                        .collect(),
                );
            }
            if !caps.skills {
            } else if let Some(slot) = payload.skills.get_mut(app) {
                *slot = Some(
                    skills
                        .values()
                        .filter(|s| s.apps.is_enabled_for(app))
                        .map(|s| s.id.clone())
                        .collect(),
                );
            }
            if !caps.prompts {
                continue;
            }
            if let Some(slot) = payload.prompts.get_mut(app) {
                *slot = state
                    .db
                    .get_prompts(app.as_str())?
                    .values()
                    .find(|p| p.enabled)
                    .map(|p| p.id.clone());
            }
            if let Some(flag) = payload.prompts_captured.get_mut(app) {
                *flag = true;
            }
        }
        Ok(payload)
    }

    /// 项目拍过快照的分组（多应用项目一次应用全部，FEAT-06）
    pub fn captured_scopes(state: &AppState, id: &str) -> Result<Vec<ProfileScope>, AppError> {
        let profile = state
            .db
            .get_profile(id)?
            .ok_or_else(|| AppError::NotFound(format!("Profile not found: {id}")))?;
        let payload: ProfilePayload = serde_json::from_str(&profile.payload)
            .map_err(|e| AppError::Config(format!("解析 profile payload 失败: {e}")))?;
        Ok(ProfileScope::ALL
            .into_iter()
            .filter(|scope| payload.scope_captured(*scope))
            .collect())
    }

    /// 当前分组激活项目与实际状态的偏离（PROF-03）。
    ///
    /// 返回 (当前项目 id, 偏离槽位, 载荷是否损坏)；没有激活项目时为 None。
    pub fn status(
        state: &AppState,
        scope: ProfileScope,
    ) -> Result<Option<(String, Vec<String>, bool)>, AppError> {
        let Some(id) = state.db.get_current_profile_id(scope.as_str())? else {
            return Ok(None);
        };
        let Some(profile) = state.db.get_profile(&id)? else {
            return Ok(None);
        };
        let stored: ProfilePayload = match serde_json::from_str(&profile.payload) {
            Ok(p) => p,
            Err(_) => return Ok(Some((id, Vec::new(), true))),
        };
        let current = Self::snapshot_current(state, scope)?;
        Ok(Some((
            id,
            diff_payload_scope(&stored, &current, scope),
            false,
        )))
    }

    /// 列出所有项目（项目实体全应用共享，current 标记按分组单独读取）
    pub fn list(state: &AppState) -> Result<Vec<Profile>, AppError> {
        state.db.get_all_profiles()
    }

    /// 创建新项目：只拍发起页所属分组的当前状态，其余分组槽位留 None
    /// （其他应用可能正处于别的项目，不能替用户拍进来）
    pub fn create(state: &AppState, name: &str, scope: ProfileScope) -> Result<Profile, AppError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(AppError::InvalidInput("Profile name is empty".to_string()));
        }
        let payload = Self::snapshot_current(state, scope)?;
        let now = chrono::Utc::now().timestamp();
        let profile = Profile {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            payload: serde_json::to_string(&payload)
                .map_err(|e| AppError::Config(format!("序列化 profile payload 失败: {e}")))?,
            sort_order: None,
            created_at: Some(now),
            updated_at: Some(now),
        };
        state.db.save_profile(&profile)?;
        Ok(profile)
    }

    /// 更新项目：重命名（作用于共享实体）和/或以当前状态重拍快照
    /// （resnapshot 只覆盖 scope 分组的槽位，其余分组原样保留；
    /// 快照重拍仅由 [`Self::apply`] 切换前的自动保存触发，UI 不再暴露手动入口）
    pub fn update(
        state: &AppState,
        id: &str,
        name: Option<String>,
        resnapshot: bool,
        scope: Option<ProfileScope>,
    ) -> Result<Profile, AppError> {
        let mut profile = state
            .db
            .get_profile(id)?
            .ok_or_else(|| AppError::InvalidInput(format!("Profile not found: {id}")))?;

        if let Some(name) = name {
            let name = name.trim().to_string();
            if name.is_empty() {
                return Err(AppError::InvalidInput("Profile name is empty".to_string()));
            }
            profile.name = name;
        }
        if resnapshot {
            let scope = scope.ok_or_else(|| {
                AppError::InvalidInput("Resnapshot requires a profile scope".to_string())
            })?;
            let mut payload: ProfilePayload = serde_json::from_str(&profile.payload)
                .map_err(|e| AppError::Config(format!("解析 profile payload 失败: {e}")))?;
            payload.merge_scope_from(&Self::snapshot_current(state, scope)?, scope);
            profile.payload = serde_json::to_string(&payload)
                .map_err(|e| AppError::Config(format!("序列化 profile payload 失败: {e}")))?;
        }
        profile.updated_at = Some(chrono::Utc::now().timestamp());
        state.db.save_profile(&profile)?;
        Ok(profile)
    }

    /// 删除项目；若删除的是某分组当前激活项目，一并清除该分组的激活标记
    pub fn delete(state: &AppState, id: &str) -> Result<(), AppError> {
        state.db.delete_profile(id)?;
        for scope in ProfileScope::ALL {
            if state.db.get_current_profile_id(scope.as_str())?.as_deref() == Some(id) {
                state.db.set_current_profile_id(scope.as_str(), None)?;
            }
        }
        Ok(())
    }

    /// 应用项目快照（best-effort，返回 warnings）
    ///
    /// 只作用于发起页所属分组内的应用，不碰其他分组的配置与 current 标记。
    /// 该分组从未拍过快照时不改动任何配置，仅标记 current 并返回提示
    /// （下次从该项目切走时，自动保存会补拍该侧快照）。
    ///
    /// **切换前会自动保存旧项目**：若当前分组已绑定到另一个项目，先把当前
    /// 状态写入那个旧项目（仅当前分组槽位），再加载目标项目。这样切走后
    /// 旧项目仍保留离开时的配置，回来时状态一致。自动保存失败时作为 warning
    /// 继续，不阻塞切换。
    ///
    /// 应用指定项目的快照到当前分组内的所有应用。
    ///
    /// 返回 `(warnings, should_stop_proxy)`：当当前分组内所有接管都被关闭、且
    /// 其它应用也没有接管时，建议调用者停止代理服务，以便 Claude Desktop 的
    /// "本地路由"总开关同步显示为关闭。
    pub async fn apply(
        state: &AppState,
        profile_id: &str,
        scope: ProfileScope,
    ) -> Result<(Vec<String>, bool), AppError> {
        let outcome = Self::apply_detailed(state, profile_id, scope).await?;
        Ok((outcome.warnings, outcome.should_stop_proxy))
    }

    /// 与 [`Self::apply`] 相同，另外返回需要恢复代理接管的应用（PROF-01）：
    /// 应用前处于接管态、但供应商切换失败的应用。恢复接管需要异步代理服务，
    /// 由调用方（命令 / 托盘）在 async runtime 中执行。
    pub async fn apply_detailed(
        state: &AppState,
        profile_id: &str,
        scope: ProfileScope,
    ) -> Result<ProfileApplyOutcome, AppError> {
        // 托盘与界面可能同时触发应用：串行执行，避免两次应用交错出混合状态（PROF-01）
        // 异步互斥（REF-17）：守卫跨 await 持有，std Mutex 会让 future 非 Send
        static APPLY_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _apply_guard = APPLY_LOCK.lock().await;

        let mut warnings = Vec::new();
        let mut provider_switch_failed = false;
        let mut restore_takeover: Vec<AppType> = Vec::new();

        // 先加载并校验目标快照，再做任何改动（PROF-01 第 1 步）：
        // 目标不存在或 payload 损坏时直接失败，旧项目不会被自动保存覆盖。
        let profile = state
            .db
            .get_profile(profile_id)?
            .ok_or_else(|| AppError::InvalidInput(format!("Profile not found: {profile_id}")))?;
        let payload: ProfilePayload = serde_json::from_str(&profile.payload)
            .map_err(|e| AppError::Config(format!("解析 profile payload 失败: {e}")))?;

        // 目标供应商配置无效的应用整体跳过（不关接管、不动扩展），避免切到一半失败
        let mut invalid_apps: Vec<AppType> = Vec::new();
        for app in scope.apps().iter() {
            if let Some(Some(target_pid)) = payload.providers.get(app) {
                let providers = state.db.get_all_providers(app.as_str())?;
                if let Some(provider) = providers.get(target_pid) {
                    if let Err(e) = ProviderService::validate_provider_settings(app, provider) {
                        warnings.push(format!(
                            "[{}] provider '{target_pid}' is invalid: {e}; this app was left unchanged",
                            app.as_str()
                        ));
                        invalid_apps.push(app.clone());
                    }
                }
            }
        }
        if !invalid_apps.is_empty() {
            provider_switch_failed = true;
        }

        // 自动保存旧项目当前状态（仅当前分组），失败不阻塞切换
        if let Some(current_id) = state.db.get_current_profile_id(scope.as_str())? {
            if current_id != profile_id {
                if let Err(e) = Self::update(state, &current_id, None, true, Some(scope)) {
                    warnings.push(format!(
                        "autosave profile '{current_id}' before switch failed: {e}"
                    ));
                }
            }
        }

        if !payload.scope_captured(scope) {
            warnings.push(format!(
                "no {} configuration captured in this project yet; marked as current without changes (it will be saved automatically when you switch away)",
                scope.as_str()
            ));
        }

        for app in scope.apps().iter() {
            let app_str = app.as_str();
            if invalid_apps.contains(app) {
                continue;
            }

            // 1. 切换项目前无条件关闭当前应用的代理接管。
            // 接管态下 live 文件属于代理；用户希望切换工作目录时总是退出当前
            // 代理环境，再按快照写入真实供应商配置。
            let had_takeover = state
                .db
                .get_proxy_config_for_app(app_str)
                .map(|c| c.enabled)
                .unwrap_or(false);
            if let Err(e) = state.proxy_service.disable_takeover_for_app(app).await {
                warnings.push(format!(
                    "[{app_str}] auto-disable proxy takeover before profile switch failed: {e}"
                ));
            }

            // 2. 供应商
            if let Some(Some(target_pid)) = payload.providers.get(app) {
                let providers = state.db.get_all_providers(app_str)?;
                if !providers.contains_key(target_pid) {
                    warnings.push(format!(
                        "[{app_str}] provider '{target_pid}' no longer exists, skipped"
                    ));
                } else {
                    let current = crate::settings::get_effective_current_provider(&state.db, app)?;
                    if current.as_deref() != Some(target_pid.as_str()) {
                        match switch_provider(state, app, target_pid).await {
                            Ok(result) => warnings.extend(result.warnings),
                            Err(e) => {
                                provider_switch_failed = true;
                                warnings.push(format!(
                                    "[{app_str}] switch provider '{target_pid}' failed: {e}; \
                                     MCP / skills / prompt for this app were left unchanged"
                                ));
                                // 切换前处于接管态：交给调用方恢复接管（PROF-01 第 3 步）
                                if had_takeover {
                                    restore_takeover.push(app.clone());
                                }
                                // 不在旧供应商上叠加新项目的 MCP / Skills / Prompt，
                                // 避免出现"一半是旧项目一半是新项目"的混合状态（PROF-01）
                                continue;
                            }
                        }
                    }
                }
            }

            // 2b. 累加模式应用：按快照增删 live 配置中的供应商（FEAT-06）
            if let Some(Some(target_ids)) = payload.live_providers.get(app) {
                warnings.extend(apply_live_provider_set(state, app, target_ids));
            }

            // 3. MCP diff（最小 toggle：仅动目标态≠当前态的条目；None = 该侧未拍过，不动）
            if let Some(Some(target_ids)) = payload.mcp.get(app) {
                let servers = state.db.get_all_mcp_servers()?;
                let current: Vec<(String, bool)> = servers
                    .values()
                    .map(|s| (s.id.clone(), s.apps.is_enabled_for(app)))
                    .collect();
                let (toggles, dangling) = plan_toggles(&current, target_ids);
                for id in dangling {
                    warnings.push(format!("[{app_str}] MCP '{id}' no longer exists, skipped"));
                }
                for (id, enabled) in toggles {
                    if let Err(e) = McpService::toggle_app(state, &id, app.clone(), enabled) {
                        warnings.push(format!(
                            "[{app_str}] toggle MCP '{id}' -> {enabled} failed: {e}"
                        ));
                    }
                }
            }

            // 4. Skills diff（SkillService 返回 anyhow::Result，收进 warning）
            if let Some(Some(target_ids)) = payload.skills.get(app) {
                let skills = state.db.get_all_installed_skills()?;
                let current: Vec<(String, bool)> = skills
                    .values()
                    .map(|s| (s.id.clone(), s.apps.is_enabled_for(app)))
                    .collect();
                let (toggles, dangling) = plan_toggles(&current, target_ids);
                for id in dangling {
                    warnings.push(format!(
                        "[{app_str}] skill '{id}' no longer exists, skipped"
                    ));
                }
                for (id, enabled) in toggles {
                    if let Err(e) = SkillService::toggle_app(&state.db, &id, app, enabled) {
                        warnings.push(format!(
                            "[{app_str}] toggle skill '{id}' -> {enabled} failed: {e}"
                        ));
                    }
                }
            }

            // 5a. 拍快照时该应用没有激活的 prompt：关闭当前激活项（PROF-02）
            let prompt_captured_as_none = matches!(payload.prompts.get(app), Some(None))
                && payload.prompts_captured.get(app).copied().unwrap_or(false);
            if prompt_captured_as_none {
                let prompts = state.db.get_prompts(app_str)?;
                if let Some(active) = prompts.values().find(|p| p.enabled) {
                    let mut disabled = active.clone();
                    disabled.enabled = false;
                    let id = disabled.id.clone();
                    if let Err(e) = PromptService::upsert_prompt(state, app.clone(), &id, disabled)
                    {
                        warnings.push(format!("[{app_str}] disable prompt '{id}' failed: {e}"));
                    }
                }
            }

            // 5. Prompt（None = 不动；已激活则幂等跳过，避免无谓的文件写与备份）
            if let Some(Some(target_prompt)) = payload.prompts.get(app) {
                let prompts = state.db.get_prompts(app_str)?;
                match prompts.get(target_prompt) {
                    None => warnings.push(format!(
                        "[{app_str}] prompt '{target_prompt}' no longer exists, skipped"
                    )),
                    Some(p) if p.enabled => {}
                    Some(_) => {
                        if let Err(e) =
                            PromptService::enable_prompt(state, app.clone(), target_prompt)
                        {
                            warnings.push(format!(
                                "[{app_str}] enable prompt '{target_prompt}' failed: {e}"
                            ));
                        }
                    }
                }
            }
        }

        // 供应商切换失败时不把该项目标为当前：否则界面显示"已在项目 X"，
        // 实际却仍在旧供应商上（PROF-01）
        if provider_switch_failed {
            warnings.push(format!(
                "profile '{profile_id}' was not marked as current because the provider switch failed"
            ));
        } else {
            state
                .db
                .set_current_profile_id(scope.as_str(), Some(profile_id))?;
            // 提示词模板里的 {{project}} 跟随新项目（PROMPT-F1）
            for app in scope.apps() {
                if let Err(e) = PromptService::rerender_active_template(state, app) {
                    warnings.push(format!(
                        "[{}] prompt template refresh failed: {e}",
                        app.as_str()
                    ));
                }
            }
        }

        // 当前分组内所有接管已关闭；若其它应用也无接管，可停止代理服务。
        // 有应用待恢复接管时代理必须继续运行。
        let should_stop_proxy =
            restore_takeover.is_empty() && !state.db.is_live_takeover_active_sync();

        Ok(ProfileApplyOutcome {
            warnings,
            should_stop_proxy,
            restore_takeover,
        })
    }

    /// 在 async runtime 中为供应商切换失败的应用恢复代理接管（PROF-01）。
    pub async fn restore_takeover(state: &AppState, apps: &[AppType]) -> Vec<String> {
        let mut warnings = Vec::new();
        for app in apps {
            if let Err(e) = state
                .proxy_service
                .set_takeover_for_app(app.as_str(), true)
                .await
            {
                warnings.push(format!(
                    "[{}] restoring proxy takeover after a failed switch failed: {e}",
                    app.as_str()
                ));
            }
        }
        warnings
    }
}

/// 测试用故障注入：置位后下一次项目内的供应商切换失败（PROF-01 接管恢复路径的测试）
#[cfg(test)]
pub(crate) static FAIL_NEXT_PROVIDER_SWITCH: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

async fn switch_provider(
    state: &AppState,
    app: &AppType,
    target_pid: &str,
) -> Result<crate::services::provider::SwitchResult, AppError> {
    #[cfg(test)]
    if FAIL_NEXT_PROVIDER_SWITCH.swap(false, std::sync::atomic::Ordering::SeqCst) {
        return Err(AppError::Message("injected switch failure".into()));
    }
    ProviderService::switch(state, app.clone(), target_pid).await
}

/// [`ProfileService::apply_detailed`] 的结果
#[derive(Debug, Default)]
pub struct ProfileApplyOutcome {
    pub warnings: Vec<String>,
    pub should_stop_proxy: bool,
    /// 应用前处于接管态、供应商切换失败后需要恢复接管的应用
    pub restore_takeover: Vec<AppType>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn test_payload_serde_roundtrip() {
        let payload = ProfilePayload {
            providers: PerApp {
                claude: Some("p1".into()),
                claude_desktop: Some("d1".into()),
                codex: None,
                ..Default::default()
            },
            mcp: PerApp {
                claude: Some(ids(&["m1", "m2"])),
                claude_desktop: Some(vec![]),
                codex: None,
                ..Default::default()
            },
            skills: PerApp {
                claude: Some(vec![]),
                claude_desktop: Some(vec![]),
                codex: Some(ids(&["s1"])),
                ..Default::default()
            },
            prompts: PerApp {
                claude: None,
                claude_desktop: None,
                codex: Some("pr1".into()),
                ..Default::default()
            },
            prompts_captured: PerApp {
                claude: true,
                claude_desktop: false,
                codex: true,
                ..Default::default()
            },
            live_providers: PerApp {
                opencode: Some(ids(&["oc1", "oc2"])),
                hermes: Some(vec![]),
                ..Default::default()
            },
        };
        let json = serde_json::to_string(&payload).unwrap();
        assert!(json.contains("\"liveProviders\""));
        // per-app key 必须与 AppType 的 serde 形式一致（claude-desktop 是连字符）
        assert!(json.contains("\"claude\""));
        assert!(json.contains("\"claude-desktop\""));
        assert!(json.contains("\"codex\""));
        let back: ProfilePayload = serde_json::from_str(&json).unwrap();
        assert_eq!(back, payload);
    }

    #[test]
    fn test_payload_tolerates_missing_fields() {
        // 前向兼容：旧版/部分字段缺失时应落到 None（"该侧未拍过"）而不是报错，
        // 应用时对缺失槽位不做任何改动
        let back: ProfilePayload =
            serde_json::from_str(r#"{"providers":{"claude":"p1"},"mcp":{"claude":["m1"]}}"#)
                .unwrap();
        assert_eq!(back.providers.claude, Some("p1".to_string()));
        assert_eq!(back.providers.claude_desktop, None);
        assert_eq!(back.providers.codex, None);
        assert_eq!(back.mcp.claude, Some(ids(&["m1"])));
        assert_eq!(back.mcp.claude_desktop, None);
        assert_eq!(back.mcp.codex, None, "missing slot means untouched");
        assert_eq!(back.prompts.codex, None);

        let empty: ProfilePayload = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, ProfilePayload::default());
    }

    #[test]
    fn test_merge_scope_from_only_touches_scope_slots() {
        // 项目 A：两侧都已拍过快照
        let mut payload = ProfilePayload {
            providers: PerApp {
                claude: Some("p1".into()),
                claude_desktop: Some("d1".into()),
                codex: Some("c1".into()),
                ..Default::default()
            },
            mcp: PerApp {
                claude: Some(ids(&["m1"])),
                claude_desktop: Some(vec![]),
                codex: Some(ids(&["m9"])),
                ..Default::default()
            },
            ..Default::default()
        };
        // 在 Claude 页"以当前状态更新"：只覆盖 claude 组槽位
        let fresh = ProfilePayload {
            providers: PerApp {
                claude: Some("p2".into()),
                claude_desktop: None,
                codex: Some("SHOULD-NOT-LEAK".into()),
                ..Default::default()
            },
            mcp: PerApp {
                claude: Some(ids(&["m2"])),
                claude_desktop: Some(vec![]),
                codex: None,
                ..Default::default()
            },
            ..Default::default()
        };
        payload.merge_scope_from(&fresh, ProfileScope::Claude);

        assert_eq!(payload.providers.claude, Some("p2".to_string()));
        assert_eq!(
            payload.providers.claude_desktop,
            Some("d1".to_string()),
            "claude-desktop slot is in its own scope, untouched by claude merge"
        );
        assert_eq!(payload.mcp.claude, Some(ids(&["m2"])));
        // codex 侧完好：既没被覆盖也没被 fresh 的值污染
        assert_eq!(payload.providers.codex, Some("c1".to_string()));
        assert_eq!(payload.mcp.codex, Some(ids(&["m9"])));
    }

    #[test]
    fn test_scope_captured_detects_per_scope_snapshot() {
        let mut payload = ProfilePayload::default();
        assert!(!payload.scope_captured(ProfileScope::Claude));
        assert!(!payload.scope_captured(ProfileScope::ClaudeDesktop));
        assert!(!payload.scope_captured(ProfileScope::Codex));

        // 只拍过 claude 组（哪怕拍到的是空集）
        payload.mcp.claude = Some(vec![]);
        assert!(payload.scope_captured(ProfileScope::Claude));
        assert!(!payload.scope_captured(ProfileScope::ClaudeDesktop));
        assert!(!payload.scope_captured(ProfileScope::Codex));

        // Desktop 槽位属于独立的 claude-desktop 组
        let mut desktop_only = ProfilePayload::default();
        desktop_only.providers.claude_desktop = Some("d1".into());
        assert!(desktop_only.scope_captured(ProfileScope::ClaudeDesktop));
        assert!(!desktop_only.scope_captured(ProfileScope::Claude));
    }

    #[test]
    fn test_per_app_get_only_supports_profile_apps() {
        let per: PerApp<Option<String>> = PerApp::default();
        assert!(per.get(&AppType::Claude).is_some());
        assert!(per.get(&AppType::ClaudeDesktop).is_some());
        assert!(per.get(&AppType::Codex).is_some());
        assert!(per.get(&AppType::Gemini).is_some());
        assert!(per.get(&AppType::GrokBuild).is_some());
        // FEAT-06：累加模式应用也纳入项目（记录 live 中的供应商集合）
        for app in AppType::all() {
            assert!(per.get(&app).is_some(), "{app:?}");
        }
    }

    #[test]
    fn test_scope_serde_and_parse_roundtrip() {
        for scope in ProfileScope::ALL {
            // DB 存储字符串（as_str/parse）与 JSON 序列化必须是同一形式
            assert_eq!(
                serde_json::to_string(&scope).unwrap(),
                format!("\"{}\"", scope.as_str())
            );
            assert_eq!(ProfileScope::parse(scope.as_str()).unwrap(), scope);
        }
        assert_eq!(
            ProfileScope::parse("opencode").unwrap(),
            ProfileScope::OpenCode
        );
        assert!(ProfileScope::parse("").is_err());
        assert!(ProfileScope::parse("vscode").is_err());
    }

    #[test]
    fn test_scope_app_grouping() {
        // Claude Code 与 Claude Desktop 各自独立成组；
        // 组内应用与 for_app 反向映射必须一致
        assert_eq!(ProfileScope::Claude.apps(), &[AppType::Claude]);
        assert_eq!(
            ProfileScope::ClaudeDesktop.apps(),
            &[AppType::ClaudeDesktop]
        );
        assert_eq!(ProfileScope::Codex.apps(), &[AppType::Codex]);
        for scope in ProfileScope::ALL {
            for app in scope.apps() {
                assert_eq!(ProfileScope::for_app(app), Some(scope));
            }
        }
        assert_eq!(
            ProfileScope::for_app(&AppType::Gemini),
            Some(ProfileScope::Gemini)
        );
        // FEAT-06：每个应用都有自己的分组
        for app in AppType::all() {
            assert!(ProfileScope::for_app(&app).is_some(), "{app:?}");
        }
    }

    #[test]
    fn test_plan_toggles_minimal_diff() {
        let current = vec![
            ("a".to_string(), true),  // 目标含 a：不动
            ("b".to_string(), false), // 目标含 b：开
            ("c".to_string(), true),  // 目标不含 c：关
            ("d".to_string(), false), // 目标不含 d：不动
        ];
        let (toggles, dangling) = plan_toggles(&current, &ids(&["a", "b", "ghost"]));
        assert_eq!(
            toggles,
            vec![("b".to_string(), true), ("c".to_string(), false)]
        );
        assert_eq!(dangling, ids(&["ghost"]));
    }

    #[test]
    fn test_plan_toggles_empty_target_disables_all_enabled() {
        let current = vec![("a".to_string(), true), ("b".to_string(), false)];
        let (toggles, dangling) = plan_toggles(&current, &[]);
        assert_eq!(toggles, vec![("a".to_string(), false)]);
        assert!(dangling.is_empty());
    }

    #[test]
    fn diff_payload_scope_reports_changed_slots_only() {
        let mut stored = ProfilePayload::default();
        stored.providers.claude = Some("p1".into());
        stored.mcp.claude = Some(vec!["a".into(), "b".into()]);
        stored.prompts_captured.claude = true;
        let mut current = stored.clone();
        current.mcp.claude = Some(vec!["b".into(), "a".into()]);
        assert!(diff_payload_scope(&stored, &current, ProfileScope::Claude).is_empty());

        current.providers.claude = Some("p2".into());
        current.prompts.claude = Some("x".into());
        // skills 未拍过快照：不比较
        current.skills.claude = Some(vec!["s".into()]);
        assert_eq!(
            diff_payload_scope(&stored, &current, ProfileScope::Claude),
            vec!["claude.provider".to_string(), "claude.prompt".to_string()]
        );
    }
}
