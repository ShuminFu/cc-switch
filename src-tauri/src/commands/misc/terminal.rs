//! 供应商终端 / 可信命令终端：构造 `LaunchSpec`，交给统一的
//! `platform::terminal::launch`（REF-14）。

#[allow(unused_imports)]
use super::*;

use crate::platform::terminal::{launch, AfterCommand, LaunchCommand, LaunchSpec, TerminalKind};

/// 创建临时配置文件并在首选终端中启动 claude
/// 使用 --settings 参数传入提供商特定的 API 配置
pub(super) fn launch_terminal_with_env(
    env_vars: Vec<(String, String)>,
    provider_id: &str,
    cwd: Option<&Path>,
) -> Result<(), String> {
    // 随机文件名，避免可预测路径（文件内含 API Key）
    let safe_provider_id: String = provider_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    let config_file = std::env::temp_dir().join(format!(
        "claude_{}_{}_{}.json",
        safe_provider_id,
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));

    write_claude_config(&config_file, &env_vars)?;

    launch(
        &TerminalKind::preferred(None),
        &provider_launch_spec(&config_file, cwd),
    )
}

/// 供应商终端：运行 `claude --settings <config>`，退出后删除含密钥的配置文件，
/// 再交还用户的交互 shell。
pub(super) fn provider_launch_spec(config_file: &Path, cwd: Option<&Path>) -> LaunchSpec {
    let config_path = config_file.to_string_lossy().into_owned();
    LaunchSpec {
        label: "claude".to_string(),
        cwd: cwd.map(Path::to_path_buf),
        banner: vec![
            "Using provider-specific claude config:".to_string(),
            config_path.clone(),
        ],
        command: LaunchCommand::Argv(vec![
            "claude".to_string(),
            "--settings".to_string(),
            config_path,
        ]),
        cleanup: vec![config_file.to_path_buf()],
        after: AfterCommand::InteractiveShell,
    }
}

/// 写入 claude 配置文件
pub(super) fn write_claude_config(
    config_file: &std::path::Path,
    env_vars: &[(String, String)],
) -> Result<(), String> {
    let mut config_obj = serde_json::Map::new();
    let mut env_obj = serde_json::Map::new();

    for (key, value) in env_vars {
        env_obj.insert(key.clone(), serde_json::Value::String(value.clone()));
    }

    config_obj.insert("env".to_string(), serde_json::Value::Object(env_obj));

    let config_json =
        serde_json::to_string_pretty(&config_obj).map_err(|e| format!("序列化配置失败: {e}"))?;

    write_private_file(config_file, config_json.as_bytes())
        .map_err(|e| format!("写入配置文件失败: {e}"))
}

/// 以仅所有者可读写（Unix 0600）的权限新建文件；文件已存在时报错，防止被预先放置的
/// 文件或符号链接劫持。
pub(super) fn write_private_file(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    f.write_all(data)?;
    f.sync_all()
}

/// 打开用户首选终端并在其中执行一段可信命令。命令退出后等待按键
/// （`read -r` / `pause`），让 `command not found` 之类的诊断信息不会随窗口
/// 一闪而过。
///
/// **Security**：`command_line` 会被原样写进 shell/batch 脚本，调用方必须
/// 保证它是可信字符串（当前只由后端硬编码调用）。
pub(crate) fn launch_terminal_running(command_line: &str, label: &str) -> Result<(), String> {
    launch(
        &TerminalKind::preferred(None),
        &trusted_launch_spec(command_line, label),
    )
}

pub(super) fn trusted_launch_spec(command_line: &str, label: &str) -> LaunchSpec {
    LaunchSpec {
        label: label.to_string(),
        cwd: None,
        banner: vec![format!("[cc-switch] Starting: {label}"), String::new()],
        command: LaunchCommand::TrustedLine(command_line.to_string()),
        cleanup: Vec::new(),
        after: AfterCommand::WaitForKey,
    }
}
