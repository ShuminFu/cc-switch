//! Startup error dialogs (migration failure, damaged or unopenable database).

use super::*;

/// 检测是否为中文环境
pub(crate) fn is_chinese_locale() -> bool {
    std::env::var("LANG")
        .or_else(|_| std::env::var("LC_ALL"))
        .or_else(|_| std::env::var("LC_MESSAGES"))
        .map(|lang| lang.starts_with("zh"))
        .unwrap_or(false)
}

/// 显示迁移错误对话框
/// 返回 true 表示用户选择重试，false 表示用户选择退出
pub(crate) fn show_migration_error_dialog(app: &tauri::AppHandle, error: &str) -> bool {
    let title = if is_chinese_locale() {
        "配置迁移失败"
    } else {
        "Migration Failed"
    };

    let message = if is_chinese_locale() {
        format!(
            "从旧版本迁移配置时发生错误：\n\n{error}\n\n\
            您的数据尚未丢失，旧配置文件仍然保留。\n\
            建议回退到旧版本 CC Switch 以保护数据。\n\n\
            点击「重试」重新尝试迁移\n\
            点击「退出」关闭程序（可回退版本后重新打开）"
        )
    } else {
        format!(
            "An error occurred while migrating configuration:\n\n{error}\n\n\
            Your data is NOT lost - the old config file is still preserved.\n\
            Consider rolling back to an older CC Switch version.\n\n\
            Click 'Retry' to attempt migration again\n\
            Click 'Exit' to close the program"
        )
    };

    let retry_text = if is_chinese_locale() {
        "重试"
    } else {
        "Retry"
    };
    let exit_text = if is_chinese_locale() {
        "退出"
    } else {
        "Exit"
    };

    // 使用 blocking_show 同步等待用户响应
    // OkCancelCustom: 第一个按钮（重试）返回 true，第二个按钮（退出）返回 false
    app.dialog()
        .message(&message)
        .title(title)
        .kind(MessageDialogKind::Error)
        .buttons(MessageDialogButtons::OkCancelCustom(
            retry_text.to_string(),
            exit_text.to_string(),
        ))
        .blocking_show()
}

/// SR-05: what to do with a database file that cannot be opened because it
/// is damaged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CorruptDbChoice {
    RestoreBackup,
    StartFresh,
    Other,
}

/// SR-05: recovery dialog for a damaged database (shown before the generic
/// retry/exit dialog). Both recovery options keep the damaged file and a
/// readable-rows SQL export in the backups folder.
pub(crate) fn show_database_corruption_dialog(
    app: &tauri::AppHandle,
    db_path: &std::path::Path,
    error: &str,
) -> CorruptDbChoice {
    let zh = is_chinese_locale();
    let title = if zh {
        "数据库文件已损坏"
    } else {
        "Database File Is Damaged"
    };
    let message = if zh {
        format!(
            "数据库文件似乎已损坏：\n\n{error}\n\n文件：{db}\n\n\
            损坏的文件会保留在 backups 文件夹中，可读取的数据会导出为 SQL 文件放在旁边。\n\n\
            「恢复最新备份」：使用最近一个完好的自动备份\n\
            「重新开始」：创建一个新的空数据库",
            db = db_path.display()
        )
    } else {
        format!(
            "The database file appears to be damaged:\n\n{error}\n\nFile: {db}\n\n\
            The damaged file is kept in the backups folder and every readable row is exported next to it as SQL.\n\n\
            'Restore latest backup' uses the newest healthy automatic backup.\n\
            'Start fresh' creates a new, empty database.",
            db = db_path.display()
        )
    };
    let (restore, fresh, other) = if zh {
        ("恢复最新备份", "重新开始", "其他选项")
    } else {
        ("Restore latest backup", "Start fresh", "More options")
    };
    let result = app
        .dialog()
        .message(&message)
        .title(title)
        .kind(MessageDialogKind::Error)
        .buttons(MessageDialogButtons::YesNoCancelCustom(
            restore.to_string(),
            fresh.to_string(),
            other.to_string(),
        ))
        .blocking_show_with_result();
    match result {
        tauri_plugin_dialog::MessageDialogResult::Yes => CorruptDbChoice::RestoreBackup,
        tauri_plugin_dialog::MessageDialogResult::No => CorruptDbChoice::StartFresh,
        tauri_plugin_dialog::MessageDialogResult::Custom(label) if label == restore => {
            CorruptDbChoice::RestoreBackup
        }
        tauri_plugin_dialog::MessageDialogResult::Custom(label) if label == fresh => {
            CorruptDbChoice::StartFresh
        }
        _ => CorruptDbChoice::Other,
    }
}

/// 显示数据库初始化/Schema 迁移失败对话框
/// 返回 true 表示用户选择重试，false 表示用户选择退出
pub(crate) fn show_database_init_error_dialog(
    app: &tauri::AppHandle,
    db_path: &std::path::Path,
    error: &str,
) -> bool {
    let title = if is_chinese_locale() {
        "数据库初始化失败"
    } else {
        "Database Initialization Failed"
    };

    let message = if is_chinese_locale() {
        format!(
            "初始化数据库或迁移数据库结构时发生错误：\n\n{error}\n\n\
            数据库文件路径：\n{db}\n\n\
            您的数据尚未丢失，应用不会自动删除数据库文件。\n\
            常见原因包括：数据库版本过新、文件损坏、权限不足、磁盘空间不足等。\n\n\
            建议：\n\
            1) 先备份整个配置目录（包含 cc-switch.db）\n\
            2) 如果提示“数据库版本过新”，请升级到更新版本\n\
            3) 如果刚升级出现异常，可回退旧版本导出/备份后再升级\n\n\
            点击「重试」重新尝试初始化\n\
            点击「退出」关闭程序",
            db = db_path.display()
        )
    } else {
        format!(
            "An error occurred while initializing or migrating the database:\n\n{error}\n\n\
            Database file path:\n{db}\n\n\
            Your data is NOT lost - the app will not delete the database automatically.\n\
            Common causes include: newer database version, corrupted file, permission issues, or low disk space.\n\n\
            Suggestions:\n\
            1) Back up the entire config directory (including cc-switch.db)\n\
            2) If you see “database version is newer”, please upgrade CC Switch\n\
            3) If this happened right after upgrading, consider rolling back to export/backup then upgrade again\n\n\
            Click 'Retry' to attempt initialization again\n\
            Click 'Exit' to close the program",
            db = db_path.display()
        )
    };

    let retry_text = if is_chinese_locale() {
        "重试"
    } else {
        "Retry"
    };
    let exit_text = if is_chinese_locale() {
        "退出"
    } else {
        "Exit"
    };

    app.dialog()
        .message(&message)
        .title(title)
        .kind(MessageDialogKind::Error)
        .buttons(MessageDialogButtons::OkCancelCustom(
            retry_text.to_string(),
            exit_text.to_string(),
        ))
        .blocking_show()
}
