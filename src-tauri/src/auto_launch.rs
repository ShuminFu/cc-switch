use crate::error::AppError;
#[cfg(not(target_os = "linux"))]
use auto_launch::{AutoLaunch, AutoLaunchBuilder};

/// 获取 macOS 上的 .app bundle 路径
/// 将 `/path/to/CC Switch.app/Contents/MacOS/CC Switch` 转换为 `/path/to/CC Switch.app`
#[cfg(target_os = "macos")]
fn get_macos_app_bundle_path(exe_path: &std::path::Path) -> Option<std::path::PathBuf> {
    let path_str = exe_path.to_string_lossy();
    // 查找 .app/Contents/MacOS/ 模式
    if let Some(app_pos) = path_str.find(".app/Contents/MacOS/") {
        let app_bundle_end = app_pos + 4; // ".app" 的结束位置
        Some(std::path::PathBuf::from(&path_str[..app_bundle_end]))
    } else {
        None
    }
}

/// 初始化 AutoLaunch 实例（Linux 由 [`linux`] 自行写入 XDG autostart 项）
#[cfg(not(target_os = "linux"))]
fn get_auto_launch() -> Result<AutoLaunch, AppError> {
    let app_name = "CC Switch";
    let exe_path =
        std::env::current_exe().map_err(|e| AppError::Message(format!("无法获取应用路径: {e}")))?;

    // macOS 需要使用 .app bundle 路径，否则 AppleScript login item 会打开终端
    #[cfg(target_os = "macos")]
    let app_path = get_macos_app_bundle_path(&exe_path).unwrap_or(exe_path);

    #[cfg(not(target_os = "macos"))]
    let app_path = exe_path;

    // 使用 AutoLaunchBuilder 消除平台差异
    // macOS: 使用 AppleScript 方式（默认），需要 .app bundle 路径
    // Windows/Linux: 使用注册表/XDG autostart
    let auto_launch = AutoLaunchBuilder::new()
        .set_app_name(app_name)
        .set_app_path(&app_path.to_string_lossy())
        .build()
        .map_err(|e| AppError::Message(format!("创建 AutoLaunch 失败: {e}")))?;

    Ok(auto_launch)
}

/// 启用开机自启
pub fn enable_auto_launch() -> Result<(), AppError> {
    #[cfg(target_os = "linux")]
    {
        linux::enable()?;
    }
    #[cfg(not(target_os = "linux"))]
    {
        let auto_launch = get_auto_launch()?;
        auto_launch
            .enable()
            .map_err(|e| AppError::Message(format!("启用开机自启失败: {e}")))?;
    }
    log::info!("已启用开机自启");
    Ok(())
}

/// 禁用开机自启
pub fn disable_auto_launch() -> Result<(), AppError> {
    #[cfg(target_os = "linux")]
    {
        linux::disable()?;
    }
    #[cfg(not(target_os = "linux"))]
    {
        let auto_launch = get_auto_launch()?;
        auto_launch
            .disable()
            .map_err(|e| AppError::Message(format!("禁用开机自启失败: {e}")))?;
    }
    log::info!("已禁用开机自启");
    Ok(())
}

/// 检查是否已启用开机自启
pub fn is_auto_launch_enabled() -> Result<bool, AppError> {
    #[cfg(target_os = "linux")]
    {
        linux::is_enabled()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let auto_launch = get_auto_launch()?;
        auto_launch
            .is_enabled()
            .map_err(|e| AppError::Message(format!("检查开机自启状态失败: {e}")))
    }
}

/// Startup reconciliation (CCS-175): make the OS entry match
/// `settings.launch_on_startup`. A missing entry is re-created, an entry that
/// points at an old path is rewritten, and an entry the settings say should
/// not exist is removed. If the OS refuses, the setting follows the OS.
pub fn reconcile_with_settings() {
    // settings.json failed to load: the in-memory defaults
    // (launch_on_startup=false) do not reflect the user's choice, so leave the
    // OS entry alone rather than deleting it.
    if crate::settings::get_settings_load_failure().is_some() {
        log::warn!("[AutoLaunch] 设置文件加载失败，跳过开机自启校准");
        return;
    }
    let wanted = crate::settings::get_settings().launch_on_startup;
    let enabled = match is_auto_launch_enabled() {
        Ok(enabled) => enabled,
        Err(e) => {
            log::warn!("[AutoLaunch] 无法读取开机自启状态，跳过校准: {e}");
            return;
        }
    };

    if wanted {
        #[cfg(target_os = "linux")]
        let stale = enabled && !linux::entry_is_current();
        #[cfg(not(target_os = "linux"))]
        let stale = false;
        if enabled && !stale {
            return;
        }
        log::info!(
            "[AutoLaunch] launch_on_startup=true 但系统项{}，重新写入",
            if enabled { "指向旧路径" } else { "缺失" }
        );
        if let Err(e) = enable_auto_launch() {
            log::warn!("[AutoLaunch] 重新启用失败，将设置改为 false: {e}");
            persist_launch_on_startup(false);
        }
    } else if enabled {
        log::info!("[AutoLaunch] launch_on_startup=false 但系统中仍有自启项，移除");
        if let Err(e) = disable_auto_launch() {
            log::warn!("[AutoLaunch] 移除自启项失败，将设置改为 true: {e}");
            persist_launch_on_startup(true);
        }
    }
}

/// Reset settings.json after a load failure with `launch_on_startup` taken
/// from the OS entry, so the next reconcile keeps the user's autostart entry
/// instead of acting on the defaults' `false` (CCS-281).
pub fn reset_settings_after_load_failure() -> Result<(), AppError> {
    let enabled = match is_auto_launch_enabled() {
        Ok(enabled) => Some(enabled),
        Err(e) => {
            log::warn!("[AutoLaunch] 无法读取开机自启状态，重置时使用默认值: {e}");
            None
        }
    };
    crate::settings::reset_settings_after_load_failure(enabled)
}

/// Persist `launch_on_startup` (the OS state is the source of truth).
pub fn persist_launch_on_startup(enabled: bool) {
    if let Err(e) = crate::settings::set_launch_on_startup(enabled) {
        log::warn!("[AutoLaunch] 保存 launch_on_startup 失败: {e}");
    }
}

/// Linux: the `auto-launch` crate writes `Exec=<path>` unquoted and uses the
/// running binary, which for an AppImage is a temporary mount that is gone at
/// the next login. We write the XDG autostart entry ourselves, pointing at
/// `$APPIMAGE` when set and quoting per the Desktop Entry spec.
#[cfg(target_os = "linux")]
pub(crate) mod linux {
    use crate::error::AppError;
    use std::path::{Path, PathBuf};

    pub(crate) const APP_NAME: &str = "CC Switch";

    /// Path to launch: the AppImage file when running from one, else the binary.
    pub(crate) fn launch_path() -> Result<PathBuf, AppError> {
        if let Some(appimage) = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(appimage));
        }
        std::env::current_exe().map_err(|e| AppError::Message(format!("无法获取应用路径: {e}")))
    }

    /// Quote one argument for an `Exec=` key: reserved characters are
    /// backslash-escaped inside double quotes, then the string-value escape
    /// doubles every backslash, and `%` becomes `%%`.
    pub(crate) fn quote_exec_arg(arg: &str) -> String {
        let mut quoted = String::with_capacity(arg.len() + 2);
        quoted.push('"');
        for ch in arg.chars() {
            match ch {
                '"' | '`' | '$' | '\\' => {
                    quoted.push('\\');
                    quoted.push(ch);
                }
                _ => quoted.push(ch),
            }
        }
        quoted.push('"');
        quoted.replace('\\', "\\\\").replace('%', "%%")
    }

    pub(crate) fn autostart_file() -> Result<PathBuf, AppError> {
        Ok(crate::config::get_home_dir()
            .join(".config")
            .join("autostart")
            .join(format!("{APP_NAME}.desktop")))
    }

    pub(crate) fn desktop_entry(launch_path: &Path) -> String {
        format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Version=1.0\n\
             Name={APP_NAME}\n\
             Comment={APP_NAME} startup script\n\
             Exec={}\n\
             StartupNotify=false\n\
             Terminal=false\n",
            quote_exec_arg(&launch_path.to_string_lossy())
        )
    }

    pub(crate) fn disable() -> Result<(), AppError> {
        let file = autostart_file()?;
        match std::fs::remove_file(&file) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(AppError::io(&file, e)),
        }
    }

    pub(crate) fn is_enabled() -> Result<bool, AppError> {
        Ok(autostart_file()?.exists())
    }

    pub(crate) fn enable() -> Result<(), AppError> {
        let file = autostart_file()?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| AppError::io(dir, e))?;
        }
        std::fs::write(&file, desktop_entry(&launch_path()?)).map_err(|e| AppError::io(&file, e))
    }

    /// `Exec=` value of a desktop entry's `[Desktop Entry]` group.
    pub(crate) fn exec_of(contents: &str) -> Option<String> {
        let mut in_entry = false;
        for line in contents.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_entry = line == "[Desktop Entry]";
                continue;
            }
            if in_entry {
                if let Some(value) = line.strip_prefix("Exec=") {
                    return Some(value.to_string());
                }
            }
        }
        None
    }

    /// Whether the existing autostart entry launches the current path.
    pub(crate) fn entry_is_current() -> bool {
        let (Ok(file), Ok(path)) = (autostart_file(), launch_path()) else {
            return true;
        };
        let Ok(contents) = std::fs::read_to_string(file) else {
            return false;
        };
        let expected = desktop_entry(&path);
        exec_of(&contents) == exec_of(&expected)
    }
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;

    #[cfg(target_os = "linux")]
    mod linux_entry {
        use super::super::linux::*;
        use std::path::Path;

        #[test]
        fn exec_quotes_paths_with_spaces_and_reserved_characters() {
            assert_eq!(
                quote_exec_arg("/home/u/My Apps/CC Switch.AppImage"),
                "\"/home/u/My Apps/CC Switch.AppImage\""
            );
            assert_eq!(quote_exec_arg("/a/$x`y\"z"), "\"/a/\\\\$x\\\\`y\\\\\"z\"");
            assert_eq!(quote_exec_arg("/a/100%"), "\"/a/100%%\"");
        }

        /// CCS-175: from an AppImage, autostart launches the quoted $APPIMAGE
        /// path, not the temporary mount the binary runs from.
        #[test]
        #[serial_test::serial]
        fn autostart_entry_points_at_the_appimage() {
            let _home = crate::test_support::TestHome::new();
            let mut env = crate::test_support::EnvVarGuard::new();
            env.set("APPIMAGE", "/home/u/Apps/CC Switch_1.0.AppImage");

            enable().expect("write entry");
            let contents = std::fs::read_to_string(autostart_file().unwrap()).unwrap();
            assert_eq!(
                exec_of(&contents).as_deref(),
                Some("\"/home/u/Apps/CC Switch_1.0.AppImage\"")
            );
            assert!(entry_is_current());

            // The AppImage moved: the existing entry is now stale.
            env.set("APPIMAGE", "/opt/CC Switch.AppImage");
            assert!(!entry_is_current());
        }

        /// CCS-175 follow-up: with a corrupt settings.json the defaults say
        /// launch_on_startup=false; reconciling must not delete the entry.
        #[test]
        #[serial_test::serial]
        fn reconcile_keeps_entry_while_settings_failed_to_load() {
            let home = crate::test_support::TestHome::new();
            let mut env = crate::test_support::EnvVarGuard::new();
            env.set("APPIMAGE", "/home/u/CC Switch.AppImage");
            enable().expect("write entry");

            let dir = home.path().join(".cc-switch");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("settings.json"), "{broken").unwrap();
            crate::settings::reload_settings().unwrap();
            assert!(crate::settings::get_settings_load_failure().is_some());
            assert!(!crate::settings::get_settings().launch_on_startup);

            crate::auto_launch::reconcile_with_settings();
            assert!(autostart_file().unwrap().exists(), "entry kept");

            // Once settings load again (still false), reconcile removes it.
            std::fs::remove_file(dir.join("settings.json")).unwrap();
            crate::settings::reload_settings().unwrap();
            crate::auto_launch::reconcile_with_settings();
            assert!(!autostart_file().unwrap().exists());
        }

        /// CCS-281: with autostart enabled, resetting the settings after a
        /// load failure records the entry, so the next reconcile keeps it.
        #[test]
        #[serial_test::serial]
        fn reset_after_a_load_failure_keeps_the_entry() {
            let home = crate::test_support::TestHome::new();
            let mut env = crate::test_support::EnvVarGuard::new();
            env.set("APPIMAGE", "/home/u/CC Switch.AppImage");
            enable().expect("write entry");

            let dir = home.path().join(".cc-switch");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("settings.json"), "{broken").unwrap();
            crate::settings::reload_settings().unwrap();
            assert!(crate::settings::get_settings_load_failure().is_some());

            crate::auto_launch::reset_settings_after_load_failure().expect("reset");
            crate::settings::reload_settings().unwrap();
            assert!(crate::settings::get_settings_load_failure().is_none());
            assert!(crate::settings::get_settings().launch_on_startup);
            crate::auto_launch::reconcile_with_settings();
            assert!(autostart_file().unwrap().exists(), "entry kept");
        }

        #[test]
        fn exec_is_read_from_the_desktop_entry_group_only() {
            let entry = desktop_entry(Path::new("/usr/bin/cc-switch"));
            assert_eq!(exec_of(&entry).as_deref(), Some("\"/usr/bin/cc-switch\""));
            assert_eq!(
                exec_of("[Other]\nExec=x\n[Desktop Entry]\nExec=y\n").as_deref(),
                Some("y")
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_get_macos_app_bundle_path_valid() {
        let exe_path = std::path::Path::new("/Applications/CC Switch.app/Contents/MacOS/CC Switch");
        let result = get_macos_app_bundle_path(exe_path);
        assert_eq!(
            result,
            Some(std::path::PathBuf::from("/Applications/CC Switch.app"))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_get_macos_app_bundle_path_with_spaces() {
        let exe_path =
            std::path::Path::new("/Users/test/My Apps/CC Switch.app/Contents/MacOS/CC Switch");
        let result = get_macos_app_bundle_path(exe_path);
        assert_eq!(
            result,
            Some(std::path::PathBuf::from(
                "/Users/test/My Apps/CC Switch.app"
            ))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_get_macos_app_bundle_path_not_in_bundle() {
        let exe_path = std::path::Path::new("/usr/local/bin/cc-switch");
        let result = get_macos_app_bundle_path(exe_path);
        assert_eq!(result, None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_get_macos_app_bundle_path_dev_build() {
        // 开发环境下的路径通常不在 .app bundle 内
        let exe_path = std::path::Path::new("/Users/dev/project/target/debug/cc-switch");
        let result = get_macos_app_bundle_path(exe_path);
        assert_eq!(result, None);
    }
}
