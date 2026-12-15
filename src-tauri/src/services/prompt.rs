use indexmap::IndexMap;

use crate::app_config::AppType;
use crate::config::write_text_file;
use crate::error::AppError;
use crate::prompt::Prompt;
use crate::prompt_files::prompt_file_path;
use crate::store::AppState;

/// 安全地获取当前 Unix 时间戳
fn get_unix_timestamp() -> Result<i64, AppError> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .map_err(|e| AppError::Message(format!("Failed to get system time: {e}")))
}

/// Read the live prompt file; `None` when it does not exist.
///
/// UTF-8 is read as is and a UTF-16 file with a byte-order mark (PowerShell 5
/// `>` redirection, Notepad "Unicode") is decoded. Any other encoding (GBK,
/// ANSI...) or a file that cannot be read is an error that names the file:
/// callers back the live text up before replacing the file, so they must not
/// replace what they could not read (CCS-228).
fn read_live_prompt(path: &std::path::Path) -> Result<Option<String>, AppError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            let path = path.display().to_string();
            return Err(AppError::localized_with_params(
                "prompts.liveFileUnreadable",
                format!("无法读取提示词文件 {path}（{e}），CC Switch 不会覆盖它。"),
                format!(
                    "Cannot read the prompt file {path} ({e}), so CC Switch will not replace it."
                ),
                vec![("path", path.clone()), ("error", e.to_string())],
            ));
        }
    };
    decode_prompt_text(&bytes).map(Some).ok_or_else(|| {
        let path = path.display().to_string();
        AppError::localized_with_params(
            "prompts.liveFileNotUtf8",
            format!("提示词文件 {path} 不是 UTF-8 文本，CC Switch 不会覆盖它。请将其另存为 UTF-8 后重试。"),
            format!("The prompt file {path} is not UTF-8 text, so CC Switch will not replace it. Save it as UTF-8 and try again."),
            vec![("path", path.clone())],
        )
    })
}

/// Text of a prompt file: UTF-8, or UTF-16 LE/BE with a byte-order mark.
fn decode_prompt_text(bytes: &[u8]) -> Option<String> {
    fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| unit([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units).ok()
    }
    if bytes.starts_with(&[0xFF, 0xFE, 0x00, 0x00]) {
        // UTF-32 LE: not decoded (it would pass as UTF-16 full of NULs).
        return None;
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, u16::from_be_bytes);
    }
    String::from_utf8(bytes.to_vec()).ok()
}

/// Save `live_content` as a new disabled `backup-<ts>` prompt, unless some
/// prompt already holds the same text.
fn backup_live_prompt(
    state: &AppState,
    app: &AppType,
    prompts: &IndexMap<String, Prompt>,
    live_content: String,
) -> Result<(), AppError> {
    if prompts
        .values()
        .any(|p| p.content.trim() == live_content.trim())
    {
        return Ok(());
    }
    let timestamp = get_unix_timestamp()?;
    let mut backup_id = format!("backup-{timestamp}");
    let mut suffix = 1;
    while prompts.contains_key(&backup_id) {
        backup_id = format!("backup-{timestamp}-{suffix}");
        suffix += 1;
    }
    let backup_prompt = Prompt {
        id: backup_id.clone(),
        name: format!(
            "原始提示词 {}",
            chrono::Local::now().format("%Y-%m-%d %H:%M")
        ),
        content: live_content,
        description: Some("自动备份的原始提示词".to_string()),
        enabled: false,
        created_at: Some(timestamp),
        updated_at: Some(timestamp),
    };
    log::info!("回填 live 提示词内容，创建备份: {backup_id}");
    state.db.save_prompt(app.as_str(), &backup_prompt)
}

pub struct PromptService;

impl PromptService {
    pub fn get_prompts(
        state: &AppState,
        app: AppType,
    ) -> Result<IndexMap<String, Prompt>, AppError> {
        state.db.get_prompts(app.as_str())
    }

    /// Save a prompt and keep the live prompt file (CLAUDE.md / AGENTS.md ...) in step.
    ///
    /// The live file is only touched when the saved prompt is, or was, the
    /// enabled one; saving any other disabled prompt (new, edited or deep-linked)
    /// never modifies it. External edits to the live file are never dropped:
    /// - disabling the enabled prompt first backfills the live text into it;
    /// - saving the enabled prompt keeps diverged live text as a backup prompt.
    pub fn upsert_prompt(
        state: &AppState,
        app: AppType,
        id: &str,
        mut prompt: Prompt,
    ) -> Result<(), AppError> {
        if id != prompt.id {
            return Err(AppError::InvalidInput(format!(
                "提示词 id 不一致: {id} != {}",
                prompt.id
            )));
        }

        let prompts = state.db.get_prompts(app.as_str())?;
        let previous = prompts.get(id);
        let was_enabled = previous.is_some_and(|p| p.enabled);

        if prompt.enabled && !was_enabled {
            // Becoming the enabled prompt: reuse enable_prompt (backfill + exclusivity).
            prompt.enabled = false;
            state.db.save_prompt(app.as_str(), &prompt)?;
            return Self::enable_prompt(state, app, id);
        }

        if !was_enabled {
            // Disabled before and after: the live file belongs to someone else.
            state.db.save_prompt(app.as_str(), &prompt)?;
            return Ok(());
        }

        let target_path = prompt_file_path(&app)?;
        let stored_content = previous.map(|p| p.content.as_str()).unwrap_or_default();
        let external_edit = read_live_prompt(&target_path)?
            .filter(|live| !live.trim().is_empty() && live.trim() != stored_content.trim());

        if prompt.enabled {
            // Saving the enabled prompt: keep external edits as a backup prompt.
            if let Some(live) = external_edit {
                backup_live_prompt(state, &app, &prompts, live)?;
            }
            state.db.save_prompt(app.as_str(), &prompt)?;
            write_text_file(&target_path, &prompt.content)?;
            return Ok(());
        }

        // Disabling the enabled prompt: backfill external edits before clearing.
        if let Some(live) = external_edit {
            if prompt.content.trim() == stored_content.trim() {
                log::info!("回填 live 提示词内容到即将禁用的提示词: {id}");
                prompt.content = live;
                prompt.updated_at = Some(get_unix_timestamp()?);
            } else {
                backup_live_prompt(state, &app, &prompts, live)?;
            }
        }
        state.db.save_prompt(app.as_str(), &prompt)?;

        let any_enabled = state
            .db
            .get_prompts(app.as_str())?
            .values()
            .any(|p| p.enabled);
        if !any_enabled && target_path.exists() {
            write_text_file(&target_path, "")?;
        }

        Ok(())
    }

    pub fn delete_prompt(state: &AppState, app: AppType, id: &str) -> Result<(), AppError> {
        let prompts = state.db.get_prompts(app.as_str())?;

        if let Some(prompt) = prompts.get(id) {
            if prompt.enabled {
                return Err(AppError::InvalidInput("无法删除已启用的提示词".to_string()));
            }
        }

        state.db.delete_prompt(app.as_str(), id)?;
        Ok(())
    }

    pub fn enable_prompt(state: &AppState, app: AppType, id: &str) -> Result<(), AppError> {
        // 回填当前 live 文件内容到已启用的提示词，或创建备份。读不出的文件
        // （非 UTF-8、无权限）直接报错：未备份的内容不能被覆盖（CCS-228）。
        let target_path = prompt_file_path(&app)?;
        if let Some(live_content) = read_live_prompt(&target_path)? {
            if !live_content.trim().is_empty() {
                let mut prompts = state.db.get_prompts(app.as_str())?;

                // 尝试回填到当前已启用的提示词
                if let Some((enabled_id, enabled_prompt)) = prompts
                    .iter_mut()
                    .find(|(_, p)| p.enabled)
                    .map(|(id, p)| (id.clone(), p))
                {
                    let timestamp = get_unix_timestamp()?;
                    enabled_prompt.content = live_content.clone();
                    enabled_prompt.updated_at = Some(timestamp);
                    log::info!("回填 live 提示词内容到已启用项: {enabled_id}");
                    state.db.save_prompt(app.as_str(), enabled_prompt)?;
                } else {
                    // 没有已启用的提示词，则创建一次备份（避免重复备份）
                    backup_live_prompt(state, &app, &prompts, live_content)?;
                }
            }
        }

        // 启用目标提示词并写入文件
        let mut prompts = state.db.get_prompts(app.as_str())?;

        for prompt in prompts.values_mut() {
            prompt.enabled = false;
        }

        if let Some(prompt) = prompts.get_mut(id) {
            prompt.enabled = true;
            write_text_file(&target_path, &prompt.content)?; // 原子写入
            state.db.save_prompt(app.as_str(), prompt)?;
        } else {
            return Err(AppError::InvalidInput(format!("提示词 {id} 不存在")));
        }

        // Save all prompts to disable others
        for (_, prompt) in prompts.iter() {
            state.db.save_prompt(app.as_str(), prompt)?;
        }

        Ok(())
    }

    /// Disable the enabled prompt of `app`, if any, through [`Self::upsert_prompt`]
    /// (external live edits are backfilled, the live file is cleared). When no
    /// CC Switch prompt is enabled the live file is left alone.
    pub fn disable_enabled_prompt(state: &AppState, app: AppType) -> Result<(), AppError> {
        let Some(mut prompt) = state
            .db
            .get_prompts(app.as_str())?
            .into_values()
            .find(|p| p.enabled)
        else {
            return Ok(());
        };
        prompt.enabled = false;
        let id = prompt.id.clone();
        Self::upsert_prompt(state, app, &id, prompt)
    }

    pub fn import_from_file(state: &AppState, app: AppType) -> Result<String, AppError> {
        let file_path = prompt_file_path(&app)?;
        let content = read_live_prompt(&file_path)?
            .ok_or_else(|| AppError::Message("提示词文件不存在".to_string()))?;
        let timestamp = get_unix_timestamp()?;

        let id = format!("imported-{timestamp}");
        let prompt = Prompt {
            id: id.clone(),
            name: format!(
                "导入的提示词 {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M")
            ),
            content,
            description: Some("从现有配置文件导入".to_string()),
            enabled: false,
            created_at: Some(timestamp),
            updated_at: Some(timestamp),
        };

        Self::upsert_prompt(state, app, &id, prompt)?;
        Ok(id)
    }

    pub fn get_current_file_content(app: AppType) -> Result<Option<String>, AppError> {
        read_live_prompt(&prompt_file_path(&app)?)
    }

    /// 首次启动时从现有提示词文件自动导入（如果存在）
    /// 返回导入的数量
    pub fn import_from_file_on_first_launch(
        state: &AppState,
        app: AppType,
    ) -> Result<usize, AppError> {
        // 幂等性保护：该应用已有提示词则跳过
        let existing = state.db.get_prompts(app.as_str())?;
        if !existing.is_empty() {
            return Ok(0);
        }

        let file_path = prompt_file_path(&app)?;

        // 读取文件内容：不存在则跳过；读不出（非 UTF-8、无权限）则报错，
        // 由调用方记录，而不是当作“没有文件”静默跳过（CCS-228）
        let Some(content) = read_live_prompt(&file_path)? else {
            return Ok(0);
        };

        // 检查内容是否为空
        if content.trim().is_empty() {
            return Ok(0);
        }

        log::info!("发现提示词文件，自动导入: {file_path:?}");

        // 创建提示词对象
        let timestamp = get_unix_timestamp()?;
        let id = format!("auto-imported-{timestamp}");
        let prompt = Prompt {
            id: id.clone(),
            name: format!(
                "Auto-imported Prompt {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M")
            ),
            content,
            description: Some("Automatically imported on first launch".to_string()),
            enabled: true, // 首次导入时自动启用
            created_at: Some(timestamp),
            updated_at: Some(timestamp),
        };

        // 保存到数据库
        state.db.save_prompt(app.as_str(), &prompt)?;

        log::info!("自动导入完成: {}", app.as_str());
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use std::sync::Arc;

    struct Fixture {
        _home: crate::test_support::TestHome,
        state: AppState,
        live: std::path::PathBuf,
    }

    fn fixture(app: AppType) -> Fixture {
        let home = crate::test_support::TestHome::new();
        crate::settings::update_settings(crate::settings::AppSettings::default()).unwrap();
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        let live = prompt_file_path(&app).unwrap();
        std::fs::create_dir_all(live.parent().unwrap()).unwrap();
        Fixture {
            _home: home,
            state,
            live,
        }
    }

    fn prompt(id: &str, content: &str, enabled: bool) -> Prompt {
        Prompt {
            id: id.to_string(),
            name: id.to_string(),
            content: content.to_string(),
            description: None,
            enabled,
            created_at: Some(1),
            updated_at: Some(1),
        }
    }

    fn stored(f: &Fixture, app: &AppType) -> IndexMap<String, Prompt> {
        f.state.db.get_prompts(app.as_str()).unwrap()
    }

    #[test]
    #[serial_test::serial]
    fn saving_disabled_prompts_never_touches_live_file() {
        let f = fixture(AppType::Codex);
        let handwritten = "# my AGENTS.md\n\nhand written\n";
        std::fs::write(&f.live, handwritten).unwrap();

        PromptService::upsert_prompt(&f.state, AppType::Codex, "p1", prompt("p1", "first", false))
            .unwrap();
        PromptService::upsert_prompt(
            &f.state,
            AppType::Codex,
            "p1",
            prompt("p1", "edited", false),
        )
        .unwrap();

        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), handwritten);
    }

    #[test]
    #[serial_test::serial]
    fn disabling_enabled_prompt_backfills_external_edits_then_clears() {
        let f = fixture(AppType::Claude);
        PromptService::upsert_prompt(&f.state, AppType::Claude, "p", prompt("p", "base", false))
            .unwrap();
        PromptService::enable_prompt(&f.state, AppType::Claude, "p").unwrap();
        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), "base");

        // Claude Code's memory feature appends to CLAUDE.md.
        std::fs::write(&f.live, "base\n- remember this\n").unwrap();

        let mut current = stored(&f, &AppType::Claude)["p"].clone();
        current.enabled = false;
        PromptService::upsert_prompt(&f.state, AppType::Claude, "p", current).unwrap();

        let prompts = stored(&f, &AppType::Claude);
        assert_eq!(prompts["p"].content, "base\n- remember this\n");
        assert!(!prompts["p"].enabled);
        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), "");
    }

    #[test]
    #[serial_test::serial]
    fn saving_enabled_prompt_keeps_diverged_live_text_as_backup() {
        let f = fixture(AppType::Claude);
        PromptService::upsert_prompt(&f.state, AppType::Claude, "p", prompt("p", "v1", false))
            .unwrap();
        PromptService::enable_prompt(&f.state, AppType::Claude, "p").unwrap();
        std::fs::write(&f.live, "v1 plus external edit").unwrap();

        PromptService::upsert_prompt(&f.state, AppType::Claude, "p", prompt("p", "v2", true))
            .unwrap();

        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), "v2");
        let prompts = stored(&f, &AppType::Claude);
        let backup = prompts
            .values()
            .find(|p| p.id.starts_with("backup-"))
            .expect("backup prompt for the external edit");
        assert_eq!(backup.content, "v1 plus external edit");
        assert!(!backup.enabled);
        assert!(prompts["p"].enabled);
    }

    #[test]
    #[serial_test::serial]
    fn deep_link_import_without_enable_leaves_live_file_alone() {
        use base64::Engine;

        let f = fixture(AppType::Codex);
        std::fs::write(&f.live, "keep me").unwrap();
        let request = crate::deeplink::DeepLinkImportRequest {
            version: "v1".to_string(),
            resource: "prompt".to_string(),
            app: Some("codex".to_string()),
            name: Some("Linked".to_string()),
            content: Some(base64::engine::general_purpose::STANDARD.encode("from link")),
            enabled: Some(false),
            ..Default::default()
        };
        crate::deeplink::import_prompt_from_deeplink(&f.state, request).unwrap();

        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), "keep me");
        assert!(stored(&f, &AppType::Codex)
            .values()
            .any(|p| p.content == "from link" && !p.enabled));
    }

    fn utf16le_with_bom(text: &str) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        bytes
    }

    /// "中文提示" in GBK: not valid UTF-8.
    const GBK_BYTES: &[u8] = &[0xD6, 0xD0, 0xCE, 0xC4, 0xCC, 0xE1, 0xCA, 0xBE];

    fn error_key(err: &AppError) -> Option<&'static str> {
        match err {
            AppError::LocalizedWithParams { key, .. } => Some(key),
            _ => None,
        }
    }

    #[test]
    #[serial_test::serial]
    fn enabling_over_a_utf16_live_file_backs_up_the_decoded_text() {
        let f = fixture(AppType::Claude);
        let original = "# 我的 CLAUDE.md\n\nwritten by PowerShell 5\n";
        std::fs::write(&f.live, utf16le_with_bom(original)).unwrap();
        PromptService::upsert_prompt(&f.state, AppType::Claude, "p", prompt("p", "new", false))
            .unwrap();

        PromptService::enable_prompt(&f.state, AppType::Claude, "p").unwrap();

        let prompts = stored(&f, &AppType::Claude);
        let backup = prompts
            .values()
            .find(|p| p.id.starts_with("backup-"))
            .expect("the UTF-16 file is kept as a backup prompt");
        assert_eq!(backup.content, original);
        assert!(prompts["p"].enabled);
        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), "new");
    }

    #[test]
    #[serial_test::serial]
    fn enabling_over_a_non_utf8_live_file_fails_and_keeps_it() {
        let f = fixture(AppType::Codex);
        std::fs::write(&f.live, GBK_BYTES).unwrap();
        PromptService::upsert_prompt(&f.state, AppType::Codex, "p", prompt("p", "new", false))
            .unwrap();

        let err = PromptService::enable_prompt(&f.state, AppType::Codex, "p").unwrap_err();

        assert_eq!(error_key(&err), Some("prompts.liveFileNotUtf8"));
        assert!(
            err.to_string().contains(&f.live.display().to_string()),
            "{err}"
        );
        assert_eq!(std::fs::read(&f.live).unwrap(), GBK_BYTES);
        let prompts = stored(&f, &AppType::Codex);
        assert!(!prompts["p"].enabled);
        assert_eq!(prompts.len(), 1, "no backup of undecodable text");
    }

    #[test]
    #[serial_test::serial]
    fn enabling_over_an_unreadable_live_path_fails_and_keeps_it() {
        // A directory cannot be read as a file, even by root.
        let f = fixture(AppType::Claude);
        std::fs::create_dir_all(f.live.join("keep")).unwrap();
        PromptService::upsert_prompt(&f.state, AppType::Claude, "p", prompt("p", "new", false))
            .unwrap();

        let err = PromptService::enable_prompt(&f.state, AppType::Claude, "p").unwrap_err();

        assert_eq!(error_key(&err), Some("prompts.liveFileUnreadable"));
        assert!(f.live.join("keep").is_dir());
        assert!(!stored(&f, &AppType::Claude)["p"].enabled);
    }

    #[cfg(unix)]
    #[test]
    #[serial_test::serial]
    fn enabling_over_a_chmod_000_live_file_fails_and_keeps_it() {
        use std::os::unix::fs::PermissionsExt;

        let f = fixture(AppType::Claude);
        std::fs::write(&f.live, "private notes").unwrap();
        std::fs::set_permissions(&f.live, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&f.live).is_ok() {
            // Root ignores permission bits; the directory test covers the path.
            eprintln!("skipped: running with privileges that bypass chmod 000");
            return;
        }
        PromptService::upsert_prompt(&f.state, AppType::Claude, "p", prompt("p", "new", false))
            .unwrap();

        let err = PromptService::enable_prompt(&f.state, AppType::Claude, "p").unwrap_err();

        assert_eq!(error_key(&err), Some("prompts.liveFileUnreadable"));
        std::fs::set_permissions(&f.live, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), "private notes");
        assert!(!stored(&f, &AppType::Claude)["p"].enabled);
    }

    #[test]
    #[serial_test::serial]
    fn deep_link_enable_over_a_non_utf8_live_file_reports_and_keeps_it() {
        use base64::Engine;

        let f = fixture(AppType::Claude);
        std::fs::write(&f.live, GBK_BYTES).unwrap();
        let request = crate::deeplink::DeepLinkImportRequest {
            version: "v1".to_string(),
            resource: "prompt".to_string(),
            app: Some("claude".to_string()),
            name: Some("Linked".to_string()),
            content: Some(base64::engine::general_purpose::STANDARD.encode("from link")),
            enabled: Some(true),
            ..Default::default()
        };

        let err = crate::deeplink::import_prompt_from_deeplink(&f.state, request).unwrap_err();

        assert_eq!(error_key(&err), Some("prompts.liveFileNotUtf8"));
        assert_eq!(std::fs::read(&f.live).unwrap(), GBK_BYTES);
        assert!(
            stored(&f, &AppType::Claude).is_empty(),
            "nothing half-imported, the link can be opened again"
        );
    }

    #[test]
    #[serial_test::serial]
    fn first_launch_import_decodes_utf16_and_reports_other_encodings() {
        let f = fixture(AppType::Claude);
        std::fs::write(&f.live, utf16le_with_bom("from notepad")).unwrap();
        assert_eq!(
            PromptService::import_from_file_on_first_launch(&f.state, AppType::Claude).unwrap(),
            1
        );
        let prompts = stored(&f, &AppType::Claude);
        assert_eq!(prompts.values().next().unwrap().content, "from notepad");

        // Same home (one TestHome per test): Codex's AGENTS.md is GBK.
        let agents = prompt_file_path(&AppType::Codex).unwrap();
        std::fs::create_dir_all(agents.parent().unwrap()).unwrap();
        std::fs::write(&agents, GBK_BYTES).unwrap();
        let err = PromptService::import_from_file_on_first_launch(&f.state, AppType::Codex)
            .expect_err("an undecodable file is reported, not skipped as missing");
        assert_eq!(error_key(&err), Some("prompts.liveFileNotUtf8"));
    }

    #[test]
    fn decodes_utf8_and_utf16_with_bom_only() {
        assert_eq!(decode_prompt_text(b"plain").as_deref(), Some("plain"));
        assert_eq!(
            decode_prompt_text(&utf16le_with_bom("é😀")).as_deref(),
            Some("é😀")
        );
        let mut be = vec![0xFE, 0xFF];
        be.extend("hi".encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(decode_prompt_text(&be).as_deref(), Some("hi"));
        assert_eq!(decode_prompt_text(GBK_BYTES), None);
        assert_eq!(decode_prompt_text(&[0xFF, 0xFE, 0x41]), None, "odd length");
        assert_eq!(decode_prompt_text(&[0xFF, 0xFE, 0, 0, 0x41, 0, 0, 0]), None);
    }

    #[test]
    #[serial_test::serial]
    fn mismatched_id_is_rejected() {
        let f = fixture(AppType::Claude);
        let err =
            PromptService::upsert_prompt(&f.state, AppType::Claude, "a", prompt("b", "x", false))
                .unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)));
        assert!(stored(&f, &AppType::Claude).is_empty());
    }
}
