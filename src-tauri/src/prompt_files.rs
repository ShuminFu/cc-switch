use std::path::PathBuf;

use crate::app_config::AppType;
use crate::error::AppError;

/// 返回指定应用所使用的提示词文件路径（由应用适配器提供，CCS-608）。
pub fn prompt_file_path(app: &AppType) -> Result<PathBuf, AppError> {
    let Some(prompts) = crate::services::provider::adapters::adapter_for(app).prompts() else {
        return Err(AppError::localized(
            "app.prompts_unsupported",
            "当前应用暂不支持 Prompts",
            "This app does not support Prompts",
        ));
    };
    let (base_dir, filename) = prompts?;
    Ok(base_dir.join(filename))
}
