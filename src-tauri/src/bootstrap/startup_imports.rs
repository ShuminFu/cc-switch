//! Startup imports: seed defaults and import what the user already has in the
//! apps' live config files. Each data kind is checked on its own (按表独立判断).
//!
//! Per-app imports are tables: adding an app is one entry.

use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::omo::{OmoVariant, SLIM, STANDARD};
use crate::store::AppState;

/// Additive-mode apps whose live providers are synced into the database on
/// every start (import is idempotent by id).
/// Imports one app's live providers into the database; returns how many changed.
type LiveProviderImport = fn(&AppState) -> Result<usize, AppError>;

const ADDITIVE_LIVE_PROVIDER_IMPORTS: &[(&str, LiveProviderImport)] = &[
    (
        "OpenCode",
        crate::services::provider::import_opencode_providers_from_live,
    ),
    (
        "OpenClaw",
        crate::services::provider::import_openclaw_providers_from_live,
    ),
    (
        "Hermes",
        crate::services::provider::import_hermes_providers_from_live,
    ),
];

/// OMO variants imported from local files when the database has none of them.
const OMO_IMPORTS: &[&OmoVariant] = &[&STANDARD, &SLIM];

/// Apps whose prompt file is imported on first launch (empty prompts table).
const PROMPT_IMPORT_APPS: &[AppType] = &[
    AppType::Claude,
    AppType::Codex,
    AppType::Gemini,
    AppType::GrokBuild,
    AppType::OpenCode,
    AppType::OpenClaw,
    AppType::Hermes,
];

/// Run every startup import, in order.
pub(crate) fn run(app_state: &AppState) {
    // 1. 初始化默认 Skills 仓库（已有内置检查：表非空则跳过）
    match app_state.db.init_default_skill_repos() {
        Ok(count) if count > 0 => {
            log::info!("✓ Initialized {count} default skill repositories");
        }
        Ok(_) => {} // 表非空，静默跳过
        Err(e) => log::warn!("✗ Failed to initialize default skill repos: {e}"),
    }

    // 1.05. Recover skill writes cut short by a crash.
    recover_interrupted_skill_writes(app_state);

    // 1.1. Skills 统一管理迁移
    migrate_skills_to_ssot_if_pending(app_state);

    // 1.5. 自动导入 live 配置 + seed 官方预设供应商
    //
    // 捕获首次运行快照：所有全新装用户都会看到欢迎弹窗介绍 CC Switch 的工作方式。
    // 读失败时默认不弹，宁可漏弹也不要因为故障打扰用户。
    let first_run_already_confirmed = crate::settings::get_settings()
        .first_run_notice_confirmed
        .unwrap_or(false);
    let fresh_install_at_startup = app_state.db.is_providers_empty().unwrap_or(false);

    import_default_live_providers(app_state);

    match app_state.db.init_default_official_providers() {
        Ok(count) if count > 0 => {
            log::info!("✓ Seeded {count} official provider(s)");
        }
        Ok(_) => {}
        Err(e) => log::warn!("✗ Failed to seed official providers: {e}"),
    }

    crate::bootstrap::background::spawn_codex_history_migrations(app_state.db.clone());

    // 老用户 / 已确认的路径由 `fresh_install_at_startup` 自行拦截，这里不做写入。
    // 字段只由前端在用户点击"我知道了"时 save_settings 回写，语义是"用户显式确认过"。
    if !first_run_already_confirmed && fresh_install_at_startup {
        log::info!("✓ First-run welcome notice pending");
    }

    import_from_live_configs(app_state);
}

/// 1.05. Finish or roll back a skill storage migration cut short by a crash,
/// put back the skills a cut-short cloud restore of an earlier version left in
/// `<SSOT>.bak` (CCS-207), then, with or without either, undo interrupted
/// skill swaps in the SSOT and every app's skills directory (CCS-246).
fn recover_interrupted_skill_writes(app_state: &AppState) {
    use crate::services::skill::SkillService;
    match SkillService::recover_interrupted_storage_migration(&app_state.db) {
        Ok(true) => log::info!("✓ Recovered an interrupted skill storage migration"),
        Ok(false) => {}
        Err(e) => log::warn!("✗ Failed to recover skill storage migration: {e}"),
    }
    crate::services::sync_protocol::recover_interrupted_restore(&app_state.db);
    SkillService::sweep_interrupted_swaps();
}

/// 1.1. Skills 统一管理迁移：当数据库迁移到 v3 结构后，自动从各应用目录导入到 SSOT。
/// 触发条件由 schema 迁移设置 settings.skills_ssot_migration_pending = true 控制。
fn migrate_skills_to_ssot_if_pending(app_state: &AppState) {
    match app_state.db.get_setting("skills_ssot_migration_pending") {
        Ok(Some(flag)) if flag == "true" || flag == "1" => {
            // 安全保护：如果用户已经有 v3 结构的 Skills 数据，就不要自动清空重建。
            let has_existing = app_state
                .db
                .get_all_installed_skills()
                .map(|skills| !skills.is_empty())
                .unwrap_or(false);

            if has_existing {
                log::info!(
                    "Detected skills_ssot_migration_pending but skills table not empty; skipping auto import."
                );
                let _ = app_state
                    .db
                    .set_setting("skills_ssot_migration_pending", "false");
            } else {
                match crate::services::skill::migrate_skills_to_ssot(&app_state.db) {
                    Ok(count) => {
                        log::info!("✓ Auto imported {count} skill(s) into SSOT");
                        if count > 0 {
                            crate::init_status::set_skills_migration_result(count);
                        }
                        let _ = app_state
                            .db
                            .set_setting("skills_ssot_migration_pending", "false");
                    }
                    Err(e) => {
                        log::warn!("✗ Failed to auto import legacy skills to SSOT: {e}");
                        crate::init_status::set_skills_migration_error(e.to_string());
                        // 保留 pending 标志，方便下次启动重试
                    }
                }
            }
        }
        Ok(_) => {} // 未开启迁移标志，静默跳过
        Err(e) => log::warn!("✗ Failed to read skills migration flag: {e}"),
    }
}

/// 自动导入 live 配置（非 additive 应用）为 "default" provider。
///
/// 先 import 后 seed 是有意为之：先把用户手动配置的 settings.json / auth.json / .env
/// 落成 "default" provider 设为 current，再追加官方预设（is_current=false）。
/// 这样用户切到官方预设时，回填机制会保护原 live 配置不丢失。
fn import_default_live_providers(app_state: &AppState) {
    for app_type in AppType::all().filter(|t| !t.is_additive_mode()) {
        if !crate::services::provider::should_import_default_config_on_startup(app_state, &app_type)
            .unwrap_or(false)
        {
            log::debug!(
                "○ {} already has providers; live import skipped",
                app_type.as_str()
            );
            continue;
        }

        match crate::services::provider::import_default_config(app_state, app_type.clone()) {
            Ok(true) => log::info!(
                "✓ Imported live config for {} as default provider",
                app_type.as_str()
            ),
            Ok(false) => log::debug!(
                "○ {} already has providers; live import skipped",
                app_type.as_str()
            ),
            Err(e) => log::debug!("○ No live config to import for {}: {e}", app_type.as_str()),
        }
    }
}

/// Live-config imports that run after the providers are seeded: additive-mode
/// providers, OMO, MCP servers and prompt files. Testable with a temp HOME.
pub(crate) fn import_from_live_configs(app_state: &AppState) {
    // 1.6. 自动同步 OpenCode / OpenClaw / Hermes 的 live providers 到数据库
    //
    // additive 模式的 import 函数按 id 幂等——新 id 执行导入，已有 id 则更新
    // settings 和 display name，所以每次启动都跑是安全的：既保证新装用户开箱
    // 可见 live 中的供应商，也让外部修改的 live 文件能在重启后同步到数据库。
    //
    // 底层 read_*_config 在文件不存在时返回默认空配置，因此新装且无
    // live 文件的用户走 Ok(0) 路径，不会产生错误日志噪音。
    for (label, import) in ADDITIVE_LIVE_PROVIDER_IMPORTS {
        match import(app_state) {
            Ok(count) if count > 0 => {
                log::info!("✓ Synced {count} {label} provider(s) from live config");
            }
            Ok(_) => log::debug!("○ No {label} provider changes from live config"),
            Err(e) => log::warn!("✗ Failed to import {label} providers: {e}"),
        }
    }

    // 2. OMO 配置导入（当数据库中无该类 provider 时，从本地文件导入）
    for variant in OMO_IMPORTS {
        import_omo_if_missing(app_state, variant);
    }

    // 3. 导入 MCP 服务器配置（表空时触发；逐应用 best-effort，应用列表来自 MCP 目标注册表）
    if app_state.db.is_mcp_table_empty().unwrap_or(false) {
        log::info!("MCP table empty, importing from live configurations...");
        match crate::services::mcp::McpService::import_from_all_apps(app_state) {
            Ok(count) if count > 0 => {
                log::info!("✓ Imported {count} MCP server(s) from live configurations");
            }
            Ok(_) => log::debug!("○ No MCP servers found to import"),
            Err(e) => log::warn!("✗ Failed to import some MCP configurations: {e}"),
        }
    }

    // 4. 导入提示词文件（表空时触发）
    if app_state.db.is_prompts_table_empty().unwrap_or(false) {
        log::info!("Prompts table empty, importing from live configurations...");
        for app in PROMPT_IMPORT_APPS {
            match crate::services::prompt::PromptService::import_from_file_on_first_launch(
                app_state,
                app.clone(),
            ) {
                Ok(count) if count > 0 => {
                    log::info!("✓ Imported {count} prompt(s) for {}", app.as_str());
                }
                Ok(_) => log::debug!("○ No prompt file found for {}", app.as_str()),
                Err(e) => log::warn!("✗ Failed to import prompt for {}: {e}", app.as_str()),
            }
        }
    }
}

fn import_omo_if_missing(app_state: &AppState, variant: &OmoVariant) {
    let label = variant.label;
    let has_variant = app_state
        .db
        .get_all_providers("opencode")
        .map(|providers| {
            providers
                .values()
                .any(|p| p.category.as_deref() == Some(variant.category))
        })
        .unwrap_or(false);
    if has_variant {
        return;
    }
    match crate::services::OmoService::import_from_local(app_state, variant) {
        Ok(provider) => {
            log::info!(
                "✓ Imported {label} config from local as provider '{}'",
                provider.name
            );
        }
        Err(AppError::OmoConfigNotFound) => {
            log::debug!("○ No {label} config to import");
        }
        Err(e) => {
            log::warn!("✗ Failed to import {label} config from local: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use crate::test_support::TestHome;
    use serial_test::serial;
    use std::sync::Arc;

    fn temp_state() -> AppState {
        AppState::new(Arc::new(Database::memory().expect("in-memory database")))
    }

    #[test]
    fn tables_cover_each_app_once() {
        let mut labels: Vec<&str> = ADDITIVE_LIVE_PROVIDER_IMPORTS
            .iter()
            .map(|(l, _)| *l)
            .collect();
        labels.dedup();
        assert_eq!(labels.len(), ADDITIVE_LIVE_PROVIDER_IMPORTS.len());
        for app in AppType::all().filter(|t| t.is_additive_mode()) {
            assert!(
                ADDITIVE_LIVE_PROVIDER_IMPORTS
                    .iter()
                    .any(|(label, _)| label.eq_ignore_ascii_case(app.as_str())),
                "additive app {} has no live provider import",
                app.as_str()
            );
        }
        assert_eq!(
            OMO_IMPORTS.iter().map(|v| v.category).collect::<Vec<_>>(),
            vec!["omo", "omo-slim"]
        );
    }

    #[test]
    #[serial]
    fn empty_home_imports_nothing_and_does_not_fail() {
        let _home = TestHome::new();
        let state = temp_state();
        import_from_live_configs(&state);
        assert!(state.db.is_mcp_table_empty().unwrap());
        assert!(state.db.is_prompts_table_empty().unwrap());
    }

    #[test]
    #[serial]
    fn live_mcp_servers_and_prompts_are_imported_into_empty_tables() {
        let home = TestHome::new();
        std::fs::create_dir_all(home.path().join(".claude")).unwrap();
        std::fs::write(
            home.path().join(".claude.json"),
            r#"{"mcpServers": {"fetch": {"type": "stdio", "command": "uvx", "args": ["mcp-server-fetch"]}}}"#,
        )
        .unwrap();
        std::fs::write(
            home.path().join(".claude").join("CLAUDE.md"),
            "# my rules\n",
        )
        .unwrap();

        let state = temp_state();
        import_from_live_configs(&state);

        let servers = state.db.get_all_mcp_servers().unwrap();
        assert!(servers["fetch"].apps.claude, "{servers:?}");
        assert!(!state.db.is_prompts_table_empty().unwrap());

        // Second start: tables are no longer empty, nothing is imported twice.
        import_from_live_configs(&state);
        assert_eq!(state.db.get_all_mcp_servers().unwrap().len(), 1);
    }

    #[test]
    #[serial]
    fn startup_undoes_interrupted_skill_swaps_without_a_migration_marker() {
        use crate::services::skill::SkillService;
        let write_skill = |dir: &std::path::Path, body: &str| {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("SKILL.md"), body).unwrap();
        };
        let _home = TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let state = temp_state();
        // A crash between the two renames of an update: `foo`'s only copy is
        // set aside in the SSOT, and a copy-mode sync left a staging copy.
        let ssot = SkillService::get_ssot_dir().unwrap();
        let aside = crate::services::skill::ssot::aside_path_for_test(&ssot, "foo");
        write_skill(&aside, "only copy");
        let app_dir = SkillService::get_app_skills_dir(&AppType::Claude).unwrap();
        let staging = crate::services::skill::ssot::staging_path_for_test(&app_dir, "bar");
        write_skill(&staging, "half copied");
        write_skill(&app_dir.join("bar"), "synced");

        recover_interrupted_skill_writes(&state);

        assert_eq!(
            std::fs::read_to_string(ssot.join("foo/SKILL.md")).unwrap(),
            "only copy"
        );
        assert!(!aside.exists());
        assert!(!staging.exists());
        assert!(app_dir.join("bar/SKILL.md").exists());
    }

    /// CCS-207: an earlier version restored a cloud snapshot by renaming the
    /// whole SSOT to `<SSOT>.bak` and copying the snapshot in; a crash in
    /// between left the only copy of a skill in the backup.
    #[test]
    #[serial]
    fn startup_puts_back_skills_a_cut_short_whole_root_restore_left_in_its_backup() {
        use crate::app_config::{InstalledSkill, SkillApps};
        use crate::services::skill::SkillService;
        let _home = TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let state = temp_state();
        state
            .db
            .save_skill(&InstalledSkill {
                id: "local:foo".into(),
                name: "foo".into(),
                description: None,
                directory: "foo".into(),
                repo_owner: None,
                repo_name: None,
                repo_branch: None,
                readme_url: None,
                apps: SkillApps::only(&AppType::Claude),
                installed_at: 1,
                content_hash: None,
                updated_at: 0,
            })
            .unwrap();
        let ssot = SkillService::get_ssot_dir().unwrap();
        let backup = ssot.with_extension("bak");
        std::fs::create_dir_all(backup.join("foo")).unwrap();
        std::fs::write(backup.join("foo/SKILL.md"), "only copy").unwrap();

        recover_interrupted_skill_writes(&state);

        assert_eq!(
            std::fs::read_to_string(ssot.join("foo/SKILL.md")).unwrap(),
            "only copy"
        );
        assert!(!backup.exists());
    }
}
