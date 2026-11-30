use std::path::PathBuf;

use crate::app_config::AppType;
use crate::error::AppError;

/// 返回指定应用所使用的提示词文件路径（由各应用的 registry 条目声明）。
pub fn prompt_file_path(app: &AppType) -> Result<PathBuf, AppError> {
    match app.entry().prompt_file {
        Some(path) => path(),
        None => Err(AppError::localized(
            "app.prompts_unsupported",
            crate::tr!("prompt.appUnsupported"),
        )),
    }
}

/// The parent directory of `primary_path`, or `~/<fallback_dir>`.
pub(crate) fn get_base_dir_with_fallback(
    primary_path: PathBuf,
    fallback_dir: &str,
) -> Result<PathBuf, AppError> {
    primary_path
        .parent()
        .map(|p| p.to_path_buf())
        .or_else(|| dirs::home_dir().map(|h| h.join(fallback_dir)))
        .ok_or_else(|| {
            AppError::localized(
                "home_dir_not_found",
                crate::tr!("config.homeDirMissing", fallback_dir),
            )
        })
}
