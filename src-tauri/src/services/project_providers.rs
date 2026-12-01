//! Per-project providers (CCS-717).
//!
//! Two binding modes (`settings.json` → `projectBindings`):
//!
//! * **project-local**: the provider is written into the project's own
//!   config files (Claude Code `.claude/settings.local.json` `env`, Codex
//!   `.codex/config.toml` model provider, Gemini `.gemini/.env`). Sessions
//!   started in that project use it whatever the global provider is, so two
//!   terminals in two projects use two providers at once. The keys written
//!   are remembered on the binding and removed exactly on unbind.
//! * **auto-switch**: when the session index (CCS-305) sees a new session
//!   whose cwd lies in a bound directory, the app's global provider is
//!   switched to the bound one. The CLI reads its config when it starts, so
//!   this affects sessions started after the switch; use project-local mode
//!   for concurrent sessions.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use toml_edit::{DocumentMut, Item};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::provider::adapters::{adapter_for, ProjectLocalFormat};
use crate::settings::{ProjectBinding, ProjectBindingMode};
use crate::store::AppState;

fn unsupported(app: &AppType) -> AppError {
    AppError::localized(
        "project_local.unsupported",
        format!("{} 不支持项目级供应商配置", app.as_str()),
        format!("{} has no project-local provider settings", app.as_str()),
    )
}

fn format_of(app: &AppType) -> Result<ProjectLocalFormat, AppError> {
    adapter_for(app)
        .project_local()
        .ok_or_else(|| unsupported(app))
}

/// Files a project-local binding writes for `app` in `project`.
pub fn project_file(app: &AppType, project: &Path) -> Result<PathBuf, AppError> {
    Ok(match format_of(app)? {
        ProjectLocalFormat::ClaudeSettingsLocal => {
            project.join(".claude").join("settings.local.json")
        }
        ProjectLocalFormat::CodexProjectToml => project.join(".codex").join("config.toml"),
        ProjectLocalFormat::GeminiDotenv => project.join(".gemini").join(".env"),
    })
}

fn string_env(provider: &Provider) -> Vec<(String, String)> {
    provider
        .settings_config
        .get("env")
        .and_then(Value::as_object)
        .map(|env| {
            env.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .filter(|(_, v)| !v.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn ensure_parent(path: &Path) -> Result<(), AppError> {
    // An operation preview (CCS-1303) creates no directories.
    if crate::dry_run::active() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    Ok(())
}

// ---- Claude: settings.local.json env -------------------------------------

fn write_claude(path: &Path, provider: &Provider, old: &[String]) -> Result<Vec<String>, AppError> {
    let env = string_env(provider);
    let managed: Vec<String> = env.iter().map(|(k, _)| format!("env.{k}")).collect();
    ensure_parent(path)?;
    crate::shared_file::update_json_file(path, |root, _| {
        let obj = root
            .as_object_mut()
            .ok_or_else(|| AppError::Config(format!("{} is not a JSON object", path.display())))?;
        let env_map = obj
            .entry("env")
            .or_insert_with(|| Value::Object(Map::new()));
        if !env_map.is_object() {
            *env_map = Value::Object(Map::new());
        }
        let env_map = env_map.as_object_mut().expect("object");
        for key in old.iter().filter_map(|k| k.strip_prefix("env.")) {
            env_map.remove(key);
        }
        for (k, v) in &env {
            env_map.insert(k.clone(), Value::String(v.clone()));
        }
        Ok(true)
    })?;
    Ok(managed)
}

fn remove_claude(path: &Path, managed: &[String]) -> Result<(), AppError> {
    if !path.exists() {
        return Ok(());
    }
    crate::shared_file::update_json_file(path, |root, _| {
        let Some(env) = root.get_mut("env").and_then(Value::as_object_mut) else {
            return Ok(false);
        };
        let mut changed = false;
        for key in managed.iter().filter_map(|k| k.strip_prefix("env.")) {
            changed |= env.remove(key).is_some();
        }
        if env.is_empty() {
            if let Some(obj) = root.as_object_mut() {
                obj.remove("env");
            }
        }
        Ok(changed)
    })?;
    Ok(())
}

// ---- Codex: .codex/config.toml --------------------------------------------

fn remove_toml_path(doc: &mut DocumentMut, path: &str) {
    let parts: Vec<&str> = path.split('.').collect();
    let Some((last, parents)) = parts.split_last() else {
        return;
    };
    let mut table = doc.as_table_mut() as &mut dyn toml_edit::TableLike;
    for key in parents {
        let Some(next) = table.get_mut(key).and_then(Item::as_table_like_mut) else {
            return;
        };
        table = next;
    }
    table.remove(last);
    if let Some((first, _)) = parts.split_first() {
        if parts.len() > 1 {
            let empty = doc
                .get(first)
                .and_then(Item::as_table_like)
                .is_some_and(|t| t.is_empty());
            if empty {
                doc.remove(first);
            }
        }
    }
}

fn parse_doc(text: &str, path: &Path) -> Result<DocumentMut, AppError> {
    text.parse::<DocumentMut>()
        .map_err(|e| AppError::Config(format!("{}: {e}", path.display())))
}

fn write_codex(path: &Path, provider: &Provider, old: &[String]) -> Result<Vec<String>, AppError> {
    let config = provider
        .settings_config
        .get("config")
        .and_then(Value::as_str)
        .unwrap_or("");
    let source = parse_doc(config, path)?;
    let name = source
        .get("model_provider")
        .and_then(Item::as_str)
        .map(str::to_string);
    let api_key = crate::codex_config::extract_codex_api_key(
        provider.settings_config.get("auth"),
        Some(config),
    );

    let mut managed = Vec::new();
    for key in ["model_provider", "model", "model_reasoning_effort"] {
        if source.get(key).is_some() {
            managed.push(key.to_string());
        }
    }
    let mut provider_table = None;
    if let Some(name) = &name {
        if let Some(table) = source
            .get("model_providers")
            .and_then(Item::as_table_like)
            .and_then(|t| t.get(name))
            .and_then(Item::as_table)
        {
            let mut table = table.clone();
            if table.get("env_key").is_none() && table.get("experimental_bearer_token").is_none() {
                if let Some(key) = &api_key {
                    table["experimental_bearer_token"] = toml_edit::value(key.as_str());
                }
            }
            managed.push(format!("model_providers.{name}"));
            provider_table = Some((name.clone(), table));
        }
    }

    ensure_parent(path)?;
    crate::shared_file::update_text_file(path, |current| {
        let mut doc = parse_doc(current.unwrap_or(""), path)?;
        for key in old {
            remove_toml_path(&mut doc, key);
        }
        for key in ["model_provider", "model", "model_reasoning_effort"] {
            if let Some(item) = source.get(key) {
                doc[key] = item.clone();
            }
        }
        if let Some((name, table)) = &provider_table {
            if doc.get("model_providers").is_none() {
                let mut parent = toml_edit::Table::new();
                parent.set_implicit(true);
                doc["model_providers"] = Item::Table(parent);
            }
            doc["model_providers"][name.as_str()] = Item::Table(table.clone());
        }
        Ok(Some(doc.to_string()))
    })?;
    Ok(managed)
}

fn remove_codex(path: &Path, managed: &[String]) -> Result<(), AppError> {
    if !path.exists() {
        return Ok(());
    }
    crate::shared_file::update_text_file(path, |current| {
        let mut doc = parse_doc(current.unwrap_or(""), path)?;
        for key in managed {
            remove_toml_path(&mut doc, key);
        }
        Ok(Some(doc.to_string()))
    })?;
    Ok(())
}

// ---- Gemini: .gemini/.env -------------------------------------------------

fn dotenv_key(line: &str) -> Option<&str> {
    let line = line.trim_start();
    if line.starts_with('#') {
        return None;
    }
    let line = line.strip_prefix("export ").unwrap_or(line);
    line.split_once('=').map(|(k, _)| k.trim())
}

fn quote_dotenv(value: &str) -> String {
    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_./:@+".contains(c))
    {
        value.to_string()
    } else {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn rewrite_dotenv(current: &str, remove: &[String], set: &[(String, String)]) -> String {
    let drop: Vec<&str> = remove
        .iter()
        .map(String::as_str)
        .chain(set.iter().map(|(k, _)| k.as_str()))
        .collect();
    let mut lines: Vec<String> = current
        .lines()
        .filter(|line| !dotenv_key(line).is_some_and(|k| drop.contains(&k)))
        .map(str::to_string)
        .collect();
    for (k, v) in set {
        lines.push(format!("{k}={}", quote_dotenv(v)));
    }
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

fn write_gemini(path: &Path, provider: &Provider, old: &[String]) -> Result<Vec<String>, AppError> {
    let env = string_env(provider);
    let managed = env.iter().map(|(k, _)| k.clone()).collect();
    ensure_parent(path)?;
    crate::shared_file::update_text_file(path, |current| {
        Ok(Some(rewrite_dotenv(current.unwrap_or(""), old, &env)))
    })?;
    Ok(managed)
}

fn remove_gemini(path: &Path, managed: &[String]) -> Result<(), AppError> {
    if !path.exists() {
        return Ok(());
    }
    crate::shared_file::update_text_file(path, |current| {
        Ok(Some(rewrite_dotenv(current.unwrap_or(""), managed, &[])))
    })?;
    Ok(())
}

// ---- bindings --------------------------------------------------------------

/// Writes `provider` into `project` (project-local mode); `old` are the keys
/// a previous binding wrote. Returns the keys written.
pub fn write_project_local(
    app: &AppType,
    project: &Path,
    provider: &Provider,
    old: &[String],
) -> Result<Vec<String>, AppError> {
    let path = project_file(app, project)?;
    match format_of(app)? {
        ProjectLocalFormat::ClaudeSettingsLocal => write_claude(&path, provider, old),
        ProjectLocalFormat::CodexProjectToml => write_codex(&path, provider, old),
        ProjectLocalFormat::GeminiDotenv => write_gemini(&path, provider, old),
    }
}

/// Removes exactly the keys a project-local binding wrote.
pub fn remove_project_local(
    app: &AppType,
    project: &Path,
    managed: &[String],
) -> Result<(), AppError> {
    let path = project_file(app, project)?;
    match format_of(app)? {
        ProjectLocalFormat::ClaudeSettingsLocal => remove_claude(&path, managed),
        ProjectLocalFormat::CodexProjectToml => remove_codex(&path, managed),
        ProjectLocalFormat::GeminiDotenv => remove_gemini(&path, managed),
    }
}

// ---- git safety (CCS-908) --------------------------------------------------

fn git(project: &Path, args: &[&str]) -> Option<std::process::Output> {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(project).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::services::tool_lifecycle::CREATE_NO_WINDOW);
    }
    cmd.output().ok()
}

/// The work tree root containing `project` (`None`: not in a git work tree).
/// Without a usable `git` binary the nearest `.git` directory counts.
fn git_work_tree(project: &Path) -> Option<PathBuf> {
    match git(project, &["rev-parse", "--show-toplevel"]) {
        Some(out) if out.status.success() => {
            let root = String::from_utf8_lossy(&out.stdout).trim().to_string();
            (!root.is_empty()).then(|| PathBuf::from(root))
        }
        Some(_) => None,
        None => project
            .ancestors()
            .find(|dir| dir.join(".git").exists())
            .map(Path::to_path_buf),
    }
}

fn git_flag(project: &Path, args: &[&str]) -> bool {
    git(project, args).is_some_and(|out| out.status.success())
}

/// Path of `file` relative to the work tree root, with `/` separators.
fn repo_relative(root: &Path, file: &Path) -> Option<String> {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let parent = file.parent()?;
    let parent = std::fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    let rel = parent.join(file.file_name()?);
    let rel = rel.strip_prefix(&root).ok()?;
    Some(
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

fn not_ignored_error(rel: &str) -> AppError {
    AppError::localized(
        "project_local.not_git_ignored",
        format!(
            "{rel} 位于 git 仓库中且未被忽略，写入 API 密钥后可能被提交。确认后会把它加入 .git/info/exclude。"
        ),
        format!(
            "{rel} is inside a git repository and not ignored, so the API key written there could be committed. Confirm to add it to .git/info/exclude."
        ),
    )
}

/// Makes sure the file a project-local binding writes cannot end up in git:
/// outside a work tree nothing is needed; an ignored file is fine; a tracked
/// file is refused; an untracked, not ignored file is added to
/// `.git/info/exclude` when `exclude` is set (the user's consent) and
/// refused otherwise.
pub fn ensure_git_ignored(project: &Path, file: &Path, exclude: bool) -> Result<(), AppError> {
    let Some(root) = git_work_tree(project) else {
        return Ok(());
    };
    let rel = repo_relative(&root, file).unwrap_or_else(|| file.display().to_string());
    if git_flag(&root, &["ls-files", "--error-unmatch", "--", &rel]) {
        return Err(AppError::localized(
            "project_local.git_tracked",
            format!("{rel} 已被 git 跟踪，不能写入 API 密钥。请先将其从仓库中移除。"),
            format!(
                "{rel} is tracked by git; an API key cannot be written there. Remove it from the repository first."
            ),
        ));
    }
    if git_flag(&root, &["check-ignore", "-q", "--", &rel]) {
        return Ok(());
    }
    if !exclude {
        return Err(not_ignored_error(&rel));
    }
    let exclude_path = match git(&root, &["rev-parse", "--git-path", "info/exclude"]) {
        Some(out) if out.status.success() => {
            let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
            if path.is_absolute() {
                path
            } else {
                root.join(path)
            }
        }
        _ => root.join(".git").join("info").join("exclude"),
    };
    ensure_parent(&exclude_path)?;
    let current = std::fs::read_to_string(&exclude_path).unwrap_or_default();
    let line = format!("/{rel}");
    if !current.lines().any(|l| l.trim() == line) {
        let mut next = current;
        if !next.is_empty() && !next.ends_with('\n') {
            next.push('\n');
        }
        next.push_str("# cc-switch project-local provider (keeps API keys out of git)\n");
        next.push_str(&line);
        next.push('\n');
        crate::config::atomic_write(&exclude_path, next.as_bytes())?;
    }
    Ok(())
}

fn normalize(path: &str) -> String {
    let trimmed = path.trim();
    let normalized = trimmed.trim_end_matches(['/', '\\']);
    if normalized.is_empty() {
        trimmed.to_string()
    } else {
        normalized.to_string()
    }
}

pub fn list() -> Vec<ProjectBinding> {
    crate::settings::get_settings().project_bindings
}

/// Adds or replaces the binding of (`path`, `app`).
/// `exclude_from_git`: the user agreed to add the written file to
/// `.git/info/exclude` when it is in a git work tree and not ignored.
pub fn bind(
    state: &AppState,
    path: &str,
    app: AppType,
    provider_id: &str,
    mode: ProjectBindingMode,
    exclude_from_git: bool,
) -> Result<ProjectBinding, AppError> {
    let path = normalize(path);
    let project = PathBuf::from(&path);
    if !project.is_dir() {
        return Err(AppError::localized(
            "project_local.not_a_directory",
            format!("目录不存在: {path}"),
            format!("Not a directory: {path}"),
        ));
    }
    let provider = state
        .db
        .get_provider_by_id(provider_id, app.as_str())?
        .ok_or_else(|| AppError::Message(format!("供应商 {provider_id} 不存在")))?;

    let mut bindings = list();
    let previous = bindings
        .iter()
        .position(|b| b.path == path && b.app == app.as_str())
        .map(|i| bindings.remove(i));
    let old_keys = previous
        .as_ref()
        .filter(|b| b.mode == ProjectBindingMode::ProjectLocal)
        .map(|b| b.managed_keys.clone())
        .unwrap_or_default();

    let managed_keys = match mode {
        ProjectBindingMode::ProjectLocal => {
            ensure_git_ignored(&project, &project_file(&app, &project)?, exclude_from_git)?;
            write_project_local(&app, &project, &provider, &old_keys)?
        }
        ProjectBindingMode::AutoSwitch => {
            if !old_keys.is_empty() {
                remove_project_local(&app, &project, &old_keys)?;
            }
            Vec::new()
        }
    };
    let binding = ProjectBinding {
        path,
        app: app.as_str().to_string(),
        provider_id: provider_id.to_string(),
        mode,
        managed_keys,
    };
    bindings.push(binding.clone());
    crate::settings::set_project_bindings(bindings)?;
    Ok(binding)
}

/// Removes the binding of (`path`, `app`) and the keys it wrote.
pub fn unbind(path: &str, app: AppType) -> Result<bool, AppError> {
    let path = normalize(path);
    let mut bindings = list();
    let Some(index) = bindings
        .iter()
        .position(|b| b.path == path && b.app == app.as_str())
    else {
        return Ok(false);
    };
    let binding = bindings.remove(index);
    if binding.mode == ProjectBindingMode::ProjectLocal && !binding.managed_keys.is_empty() {
        remove_project_local(&app, Path::new(&binding.path), &binding.managed_keys)?;
    }
    crate::settings::set_project_bindings(bindings)?;
    Ok(true)
}

/// Re-writes the managed keys of every project-local binding of
/// `provider` after it was edited (CCS-1020): a rotated key or base URL
/// reaches the bound projects. Failures are logged per project.
pub fn refresh_bindings_for_provider(app: &AppType, provider: &Provider) {
    let mut bindings = list();
    let mut changed = false;
    for binding in bindings.iter_mut().filter(|b| {
        b.mode == ProjectBindingMode::ProjectLocal
            && b.app == app.as_str()
            && b.provider_id == provider.id
    }) {
        match write_project_local(
            app,
            Path::new(&binding.path),
            provider,
            &binding.managed_keys,
        ) {
            Ok(keys) => {
                changed |= keys != binding.managed_keys;
                binding.managed_keys = keys;
            }
            Err(err) => log::warn!(
                "Project binding {} not updated after editing provider '{}': {err}",
                binding.path,
                provider.id
            ),
        }
    }
    if changed {
        if let Err(err) = crate::settings::set_project_bindings(bindings) {
            log::warn!("Failed to save the project bindings: {err}");
        }
    }
}

/// Removes every binding of a deleted provider and the keys its
/// project-local bindings wrote (CCS-1020). Returns the removed bindings.
pub fn remove_bindings_for_provider(app: &AppType, provider_id: &str) -> Vec<ProjectBinding> {
    let (removed, kept): (Vec<ProjectBinding>, Vec<ProjectBinding>) = list()
        .into_iter()
        .partition(|b| b.app == app.as_str() && b.provider_id == provider_id);
    if removed.is_empty() {
        return removed;
    }
    for binding in &removed {
        if binding.mode == ProjectBindingMode::ProjectLocal && !binding.managed_keys.is_empty() {
            if let Err(err) =
                remove_project_local(app, Path::new(&binding.path), &binding.managed_keys)
            {
                log::warn!(
                    "Keys of the binding {} were not removed from the project: {err}",
                    binding.path
                );
            }
        }
    }
    if let Err(err) = crate::settings::set_project_bindings(kept) {
        log::warn!("Failed to save the project bindings: {err}");
    }
    removed
}

fn is_within(cwd: &Path, dir: &Path) -> bool {
    cwd.starts_with(dir)
}

/// The auto-switch binding for a session of `app` started in `cwd`: the one
/// with the deepest directory containing `cwd`.
pub fn auto_switch_target<'a>(
    bindings: &'a [ProjectBinding],
    app: &str,
    cwd: &str,
) -> Option<&'a ProjectBinding> {
    let cwd = Path::new(cwd);
    bindings
        .iter()
        .filter(|b| b.mode == ProjectBindingMode::AutoSwitch && b.app == app)
        .filter(|b| is_within(cwd, Path::new(&b.path)))
        .max_by_key(|b| Path::new(&b.path).components().count())
}

/// One pass of the auto-switch watcher: for sessions created after `since`
/// (ms), switches to the bound provider of the newest one per app. Returns
/// the newest creation time seen and the switches made (app, provider).
pub fn auto_switch_pass(
    state: &AppState,
    sessions: &[crate::session_manager::SessionMeta],
    since: i64,
) -> (i64, Vec<(AppType, String)>) {
    let bindings = list();
    let mut newest = since;
    let mut latest: std::collections::BTreeMap<String, (i64, &ProjectBinding)> = Default::default();
    for session in sessions {
        let Some(created) = session.created_at else {
            continue;
        };
        newest = newest.max(created);
        if created <= since {
            continue;
        }
        let Some(cwd) = session.project_dir.as_deref() else {
            continue;
        };
        if let Some(binding) = auto_switch_target(&bindings, &session.provider_id, cwd) {
            let slot = latest
                .entry(session.provider_id.clone())
                .or_insert((created, binding));
            if created >= slot.0 {
                *slot = (created, binding);
            }
        }
    }
    let mut switched = Vec::new();
    for (app, (_, binding)) in latest {
        let Ok(app_type) = app.parse::<AppType>() else {
            continue;
        };
        let current = crate::settings::get_effective_current_provider(&state.db, &app_type)
            .ok()
            .flatten();
        if current.as_deref() == Some(binding.provider_id.as_str()) {
            continue;
        }
        // The pipeline records the switch (source AutoSwitch) and runs the
        // post-switch hook: tray, event, recent providers (CCS-1201).
        match crate::services::ProviderService::switch_with(
            state,
            app_type.clone(),
            &binding.provider_id,
            &crate::services::provider::SwitchContext::new(
                crate::services::switch_history::SwitchSource::AutoSwitch,
            ),
        ) {
            Ok(_) => {
                log::info!(
                    "Auto-switched {app} to '{}' for a session in {}",
                    binding.provider_id,
                    binding.path
                );
                switched.push((app_type, binding.provider_id.clone()));
            }
            Err(err) => log::warn!("Auto-switch of {app} failed: {err}"),
        }
    }
    (newest, switched)
}

/// Where the watcher reads the time and the session index (CCS-1404: tests
/// pass a fixed clock and fake sessions).
pub trait WatchSources {
    fn now_ms(&self) -> i64;
    /// Sessions whose files appeared (or became readable) since the
    /// previous call; never a full scan (CCS-1302).
    fn new_sessions(&self, since_ms: i64) -> Vec<crate::session_manager::SessionMeta>;
}

/// The real clock and an incremental read of the session files.
#[derive(Default)]
pub struct SystemSources {
    index: std::sync::Mutex<crate::session_manager::watch_index::IncrementalIndex>,
}

impl WatchSources for SystemSources {
    fn now_ms(&self) -> i64 {
        chrono::Utc::now().timestamp_millis()
    }

    fn new_sessions(&self, since_ms: i64) -> Vec<crate::session_manager::SessionMeta> {
        let sources = crate::session_manager::watch_index::auto_switch_sources();
        self.index
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .changed_sessions(&sources, since_ms)
    }
}

/// One tick of the watcher: without auto-switch bindings it only moves
/// `since` to now; otherwise it reads the sessions that are new since the
/// last tick and runs [`auto_switch_pass`]. Returns the new `since` and the
/// switches made.
pub fn watch_tick(
    state: &AppState,
    sources: &dyn WatchSources,
    since: i64,
) -> (i64, Vec<(AppType, String)>) {
    if !list()
        .iter()
        .any(|b| b.mode == ProjectBindingMode::AutoSwitch)
    {
        return (sources.now_ms(), Vec::new());
    }
    auto_switch_pass(state, &sources.new_sessions(since), since)
}

/// Background watcher (CCS-717): checks for new sessions in auto-switch
/// directories every 20 s while such bindings exist, reading only session
/// files that are new since the last tick (CCS-1302).
pub fn spawn_auto_switch_watcher(app_handle: tauri::AppHandle) {
    use tauri::Manager;
    let sources = std::sync::Arc::new(SystemSources::default());
    tauri::async_runtime::spawn(async move {
        let mut since = sources.now_ms();
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(20));
        loop {
            interval.tick().await;
            let handle = app_handle.clone();
            let sources = sources.clone();
            let from = since;
            let pass = tauri::async_runtime::spawn_blocking(move || {
                let state = handle.state::<AppState>();
                watch_tick(&state, sources.as_ref(), from).0
            })
            .await;
            match pass {
                Ok(newest) => since = newest,
                Err(err) => log::warn!("Auto-switch watcher pass failed: {err}"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn claude_provider(id: &str, url: &str) -> Provider {
        Provider::with_id(
            id.into(),
            id.into(),
            json!({ "env": { "ANTHROPIC_BASE_URL": url, "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}") } }),
            None,
        )
    }

    /// Claude Code's precedence: user settings < project settings.local.json.
    fn effective_claude_env(user: &Path, project: &Path) -> Map<String, Value> {
        let mut env = Map::new();
        for file in [
            user.to_path_buf(),
            project.join(".claude").join("settings.local.json"),
        ] {
            if let Ok(text) = std::fs::read_to_string(&file) {
                let value: Value = serde_json::from_str(&text).unwrap();
                if let Some(map) = value.get("env").and_then(Value::as_object) {
                    env.extend(map.clone());
                }
            }
        }
        env
    }

    #[test]
    fn two_projects_use_two_providers_at_once() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("home/.claude/settings.json");
        std::fs::create_dir_all(user.parent().unwrap()).unwrap();
        std::fs::write(
            &user,
            r#"{"env":{"ANTHROPIC_BASE_URL":"https://global.test","ANTHROPIC_AUTH_TOKEN":"sk-g"},"theme":"dark"}"#,
        )
        .unwrap();
        let p1 = tmp.path().join("p1");
        let p2 = tmp.path().join("p2");
        std::fs::create_dir_all(p1.join(".claude")).unwrap();
        std::fs::create_dir_all(&p2).unwrap();
        // A pre-existing local file keeps its own keys.
        std::fs::write(
            p1.join(".claude/settings.local.json"),
            r#"{"permissions":{"allow":["Bash(ls)"]},"env":{"MY_FLAG":"1"}}"#,
        )
        .unwrap();

        let a = write_project_local(
            &AppType::Claude,
            &p1,
            &claude_provider("a", "https://a.test"),
            &[],
        )
        .unwrap();
        write_project_local(
            &AppType::Claude,
            &p2,
            &claude_provider("b", "https://b.test"),
            &[],
        )
        .unwrap();

        let env1 = effective_claude_env(&user, &p1);
        let env2 = effective_claude_env(&user, &p2);
        assert_eq!(env1["ANTHROPIC_BASE_URL"], "https://a.test");
        assert_eq!(env1["ANTHROPIC_AUTH_TOKEN"], "sk-a");
        assert_eq!(env2["ANTHROPIC_BASE_URL"], "https://b.test");
        assert_eq!(env2["ANTHROPIC_AUTH_TOKEN"], "sk-b");
        assert_eq!(env1["MY_FLAG"], "1");

        // Unbinding removes exactly what was written.
        remove_project_local(&AppType::Claude, &p1, &a).unwrap();
        let local: Value = serde_json::from_str(
            &std::fs::read_to_string(p1.join(".claude/settings.local.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            local,
            json!({"permissions":{"allow":["Bash(ls)"]},"env":{"MY_FLAG":"1"}})
        );
        assert_eq!(
            effective_claude_env(&user, &p1)["ANTHROPIC_BASE_URL"],
            "https://global.test"
        );
    }

    #[test]
    fn codex_and_gemini_project_files_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path();
        let codex = Provider::with_id(
            "c".into(),
            "C".into(),
            json!({
                "auth": { "OPENAI_API_KEY": "sk-codex" },
                "config": "model_provider = \"relay\"\nmodel = \"gpt-x\"\n\n[model_providers.relay]\nname = \"relay\"\nbase_url = \"https://relay.test/v1\"\nwire_api = \"responses\"\n",
            }),
            None,
        );
        std::fs::create_dir_all(project.join(".codex")).unwrap();
        std::fs::write(
            project.join(".codex/config.toml"),
            "# mine\napproval_policy = \"never\"\n",
        )
        .unwrap();
        let keys = write_project_local(&AppType::Codex, project, &codex, &[]).unwrap();
        let text = std::fs::read_to_string(project.join(".codex/config.toml")).unwrap();
        let doc: DocumentMut = text.parse().unwrap();
        assert_eq!(doc["model_provider"].as_str(), Some("relay"));
        assert_eq!(
            doc["model_providers"]["relay"]["experimental_bearer_token"].as_str(),
            Some("sk-codex")
        );
        assert!(text.contains("# mine"));
        remove_project_local(&AppType::Codex, project, &keys).unwrap();
        let after: DocumentMut = std::fs::read_to_string(project.join(".codex/config.toml"))
            .unwrap()
            .parse()
            .unwrap();
        assert!(after.get("model_provider").is_none());
        assert!(after.get("model_providers").is_none());
        assert_eq!(after["approval_policy"].as_str(), Some("never"));

        let gemini = Provider::with_id(
            "g".into(),
            "G".into(),
            json!({ "env": { "GEMINI_API_KEY": "k 1", "GOOGLE_GEMINI_BASE_URL": "https://g.test" } }),
            None,
        );
        std::fs::create_dir_all(project.join(".gemini")).unwrap();
        std::fs::write(
            project.join(".gemini/.env"),
            "OTHER=x\nGEMINI_API_KEY=old\n",
        )
        .unwrap();
        let keys = write_project_local(&AppType::Gemini, project, &gemini, &[]).unwrap();
        let env = std::fs::read_to_string(project.join(".gemini/.env")).unwrap();
        assert!(env.contains("OTHER=x"));
        assert!(env.contains("GEMINI_API_KEY=\"k 1\""));
        assert!(!env.contains("old"));
        remove_project_local(&AppType::Gemini, project, &keys).unwrap();
        assert_eq!(
            std::fs::read_to_string(project.join(".gemini/.env")).unwrap(),
            "OTHER=x\n"
        );

        assert!(write_project_local(&AppType::OpenCode, project, &gemini, &[]).is_err());
    }

    #[test]
    fn auto_switch_picks_the_deepest_matching_binding() {
        let binding = |path: &str, provider: &str, mode| ProjectBinding {
            path: path.into(),
            app: "claude".into(),
            provider_id: provider.into(),
            mode,
            managed_keys: Vec::new(),
        };
        let bindings = vec![
            binding("/work", "outer", ProjectBindingMode::AutoSwitch),
            binding("/work/api", "inner", ProjectBindingMode::AutoSwitch),
            binding("/work/api/x", "local", ProjectBindingMode::ProjectLocal),
        ];
        let pick = |cwd: &str| {
            auto_switch_target(&bindings, "claude", cwd).map(|b| b.provider_id.as_str())
        };
        assert_eq!(pick("/work/api/x/src"), Some("inner"));
        assert_eq!(pick("/work/web"), Some("outer"));
        assert_eq!(pick("/workshop"), None);
        assert_eq!(auto_switch_target(&bindings, "codex", "/work"), None);
    }

    fn git_init(dir: &Path) -> bool {
        std::process::Command::new("git")
            .arg("init")
            .arg("-q")
            .arg(dir)
            .status()
            .is_ok_and(|s| s.success())
    }

    fn git_status(dir: &Path) -> String {
        let out = std::process::Command::new("git")
            .args(["status", "--porcelain", "--untracked-files=all"])
            .current_dir(dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// CCS-908: binding in a git repository needs consent, then leaves
    /// `git status` clean; without consent it fails with an explanation.
    #[test]
    fn project_local_binding_keeps_keys_out_of_git() {
        let repo = tempfile::tempdir().unwrap();
        if !git_init(repo.path()) {
            eprintln!("git not available; skipping");
            return;
        }
        for app in [AppType::Claude, AppType::Codex, AppType::Gemini] {
            let file = project_file(&app, repo.path()).unwrap();
            let err = ensure_git_ignored(repo.path(), &file, false).unwrap_err();
            assert_eq!(err.code(), Some("project_local.not_git_ignored"), "{err}");
            assert!(err.to_string().contains("not ignored"), "{err}");
            assert!(!file.exists(), "nothing written without consent");

            ensure_git_ignored(repo.path(), &file, true).unwrap();
            let provider = Provider::with_id(
                "p".into(),
                "p".into(),
                json!({
                    "env": { "ANTHROPIC_AUTH_TOKEN": "sk-x-123", "GEMINI_API_KEY": "g-123" },
                    "auth": { "OPENAI_API_KEY": "sk-o-123" },
                    "config": "model_provider = \"r\"\n[model_providers.r]\nbase_url = \"https://r.example\"\n"
                }),
                None,
            );
            write_project_local(&app, repo.path(), &provider, &[]).unwrap();
            assert!(file.exists());
            assert_eq!(git_status(repo.path()), "", "{app:?} left git status dirty");
            // Idempotent: a second consent does not duplicate the line.
            ensure_git_ignored(repo.path(), &file, true).unwrap();
        }
        let exclude = std::fs::read_to_string(repo.path().join(".git/info/exclude")).unwrap();
        assert_eq!(exclude.matches("/.claude/settings.local.json").count(), 1);
    }

    #[test]
    fn already_ignored_and_tracked_files() {
        let repo = tempfile::tempdir().unwrap();
        if !git_init(repo.path()) {
            return;
        }
        let file = project_file(&AppType::Gemini, repo.path()).unwrap();
        std::fs::write(repo.path().join(".gitignore"), ".gemini/\n").unwrap();
        ensure_git_ignored(repo.path(), &file, false).unwrap();

        // A tracked file is refused even with consent.
        std::fs::remove_file(repo.path().join(".gitignore")).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "A=1\n").unwrap();
        assert!(std::process::Command::new("git")
            .args(["add", "-f", ".gemini/.env"])
            .current_dir(repo.path())
            .status()
            .unwrap()
            .success());
        let err = ensure_git_ignored(repo.path(), &file, true).unwrap_err();
        assert_eq!(err.code(), Some("project_local.git_tracked"));

        // Outside a work tree nothing is checked.
        let plain = tempfile::tempdir().unwrap();
        let file = project_file(&AppType::Claude, plain.path()).unwrap();
        ensure_git_ignored(plain.path(), &file, false).unwrap();
    }

    /// CCS-1404: the watcher tick against fake sessions and a fixed clock.
    mod watcher {
        use super::super::*;
        use crate::services::provider::pipeline_tests::{state_with_claude, TestHome};
        use crate::services::switch_history::{SwitchHistory, SwitchSource};
        use crate::session_manager::SessionMeta;
        use serial_test::serial;

        struct Fake {
            now: i64,
            sessions: Vec<SessionMeta>,
        }

        impl WatchSources for Fake {
            fn now_ms(&self) -> i64 {
                self.now
            }
            fn new_sessions(&self, _since_ms: i64) -> Vec<SessionMeta> {
                self.sessions.clone()
            }
        }

        fn session(cwd: &str, created: i64) -> SessionMeta {
            SessionMeta {
                provider_id: "claude".into(),
                session_id: format!("s-{created}"),
                title: None,
                summary: None,
                project_dir: Some(cwd.into()),
                created_at: Some(created),
                last_active_at: None,
                source_path: None,
                resume_command: None,
            }
        }

        fn auto(path: &str, provider: &str) -> ProjectBinding {
            ProjectBinding {
                path: path.into(),
                app: "claude".into(),
                provider_id: provider.into(),
                mode: ProjectBindingMode::AutoSwitch,
                managed_keys: Vec::new(),
            }
        }

        fn current(state: &AppState) -> Option<String> {
            crate::settings::get_effective_current_provider(&state.db, &AppType::Claude).unwrap()
        }

        #[test]
        #[serial]
        fn tick_switches_to_the_deepest_binding_of_new_sessions_only() {
            let _home = TestHome::new();
            let state = state_with_claude(&["outer", "inner", "base"]);
            crate::services::ProviderService::switch(&state, AppType::Claude, "base").unwrap();

            // Without bindings the tick only moves `since`.
            let fake = Fake {
                now: 5_000,
                sessions: vec![session("/work/api/src", 2_000)],
            };
            assert_eq!(watch_tick(&state, &fake, 1_000), (5_000, Vec::new()));
            assert_eq!(current(&state).as_deref(), Some("base"));

            crate::settings::set_project_bindings(vec![
                auto("/work", "outer"),
                auto("/work/api", "inner"),
            ])
            .unwrap();

            // A session from before `since` is ignored.
            let old = Fake {
                now: 5_000,
                sessions: vec![session("/work/api/src", 900)],
            };
            let (since, switched) = watch_tick(&state, &old, 1_000);
            assert!(switched.is_empty());
            assert_eq!(since, 1_000);
            assert_eq!(current(&state).as_deref(), Some("base"));

            // A new session in /work/api switches to the deepest binding.
            let new = Fake {
                now: 5_000,
                sessions: vec![session("/work/api/src", 2_000)],
            };
            let (since, switched) = watch_tick(&state, &new, 1_000);
            assert_eq!(since, 2_000);
            assert_eq!(switched, vec![(AppType::Claude, "inner".to_string())]);
            assert_eq!(current(&state).as_deref(), Some("inner"));
            let entry = SwitchHistory::default_store().list(Some("claude"))[0].clone();
            assert_eq!(entry.source, Some(SwitchSource::AutoSwitch));

            // The current provider is not switched again.
            let again = Fake {
                now: 6_000,
                sessions: vec![session("/work/api/x", 3_000)],
            };
            let entries = SwitchHistory::default_store().list(None).len();
            let (_, switched) = watch_tick(&state, &again, 2_000);
            assert!(switched.is_empty());
            assert_eq!(SwitchHistory::default_store().list(None).len(), entries);
            crate::settings::set_project_bindings(Vec::new()).unwrap();
        }

        #[test]
        #[serial]
        fn tick_with_a_binding_to_a_deleted_provider_does_not_panic() {
            let _home = TestHome::new();
            let state = state_with_claude(&["base"]);
            crate::services::ProviderService::switch(&state, AppType::Claude, "base").unwrap();
            crate::settings::set_project_bindings(vec![auto("/gone", "deleted")]).unwrap();
            let fake = Fake {
                now: 5_000,
                sessions: vec![session("/gone/x", 2_000)],
            };
            let (since, switched) = watch_tick(&state, &fake, 1_000);
            assert_eq!(since, 2_000);
            assert!(switched.is_empty());
            assert_eq!(current(&state).as_deref(), Some("base"));
            crate::settings::set_project_bindings(Vec::new()).unwrap();
        }
    }
}
