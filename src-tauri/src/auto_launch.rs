use crate::error::AppError;
use auto_launch::{AutoLaunch, AutoLaunchBuilder};
use std::path::{Component, Path, PathBuf};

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

/// 初始化 AutoLaunch 实例
fn get_auto_launch() -> Result<AutoLaunch, AppError> {
    let app_name = "CC Switch";
    let exe_path =
        std::env::current_exe().map_err(|e| AppError::Message(format!("无法获取应用路径: {e}")))?;

    // macOS 需要使用 .app bundle 路径，否则 AppleScript login item 会打开终端
    #[cfg(target_os = "macos")]
    let app_path = get_macos_app_bundle_path(&exe_path)
        .unwrap_or(exe_path)
        .to_string_lossy()
        .to_string();

    // Linux: AppImage 需使用稳定的 $APPIMAGE 路径（而非每次启动都不同的挂载点），
    // 且 auto-launch 会把 app_path 原样写入 `Exec=`，需按 Desktop Entry 规范转义。
    #[cfg(target_os = "linux")]
    let app_path = linux_autostart_app_path(&exe_path);

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let app_path = exe_path.to_string_lossy().to_string();

    // 使用 AutoLaunchBuilder 消除平台差异
    // macOS: 使用 AppleScript 方式（默认），需要 .app bundle 路径
    // Windows/Linux: 使用注册表/XDG autostart
    let auto_launch = AutoLaunchBuilder::new()
        .set_app_name(app_name)
        .set_app_path(&app_path)
        .build()
        .map_err(|e| AppError::Message(format!("创建 AutoLaunch 失败: {e}")))?;

    Ok(auto_launch)
}

/// 启用开机自启
pub fn enable_auto_launch() -> Result<(), AppError> {
    let auto_launch = get_auto_launch()?;
    auto_launch
        .enable()
        .map_err(|e| AppError::Message(format!("启用开机自启失败: {e}")))?;
    log::info!("已启用开机自启");
    Ok(())
}

/// 禁用开机自启
pub fn disable_auto_launch() -> Result<(), AppError> {
    let auto_launch = get_auto_launch()?;
    auto_launch
        .disable()
        .map_err(|e| AppError::Message(format!("禁用开机自启失败: {e}")))?;
    log::info!("已禁用开机自启");
    Ok(())
}

/// 检查是否已启用开机自启
pub fn is_auto_launch_enabled() -> Result<bool, AppError> {
    let auto_launch = get_auto_launch()?;
    auto_launch
        .is_enabled()
        .map_err(|e| AppError::Message(format!("检查开机自启状态失败: {e}")))
}

// ============================================================
// Linux XDG autostart 辅助函数
// ============================================================

/// 选择 Linux 开机自启应执行的程序路径。
///
/// AppImage 运行时 `current_exe` 位于每次启动都会变化的挂载点
/// `{temp_dir}/.mount_XXXX/...`，下次开机即失效；此时改用 `$APPIMAGE`
/// 指向的 AppImage 文件本身。`APPIMAGE` 会被子进程继承，因此仅当
/// `current_exe` 确实位于 AppImage 挂载点下时才采用它（调用方另需确认其为文件）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn select_linux_launch_target(
    current_exe: &Path,
    appimage: Option<&Path>,
    temp_dir: &Path,
) -> PathBuf {
    let running_from_appimage_mount = current_exe
        .strip_prefix(temp_dir)
        .ok()
        .and_then(|rest| rest.components().next())
        .is_some_and(|first| match first {
            Component::Normal(name) => name.to_string_lossy().starts_with(".mount_"),
            _ => false,
        });

    match appimage {
        Some(appimage) if running_from_appimage_mount && !appimage.as_os_str().is_empty() => {
            appimage.to_path_buf()
        }
        _ => current_exe.to_path_buf(),
    }
}

/// Desktop Entry 规范中 `Exec` 参数的保留字符：出现任一字符时整个参数需加引号。
const DESKTOP_EXEC_RESERVED: &[char] = &[
    ' ', '\t', '\n', '\r', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(',
    ')', '`',
];

/// 将路径转义为 Desktop Entry `Exec` 中的单个参数。
///
/// - 含保留字符时用双引号包裹。规范规定字符串转义（`\\` → `\`）先于 Exec
///   引号规则生效，因此引号内 `"`、`` ` ``、`$` 写作 `\\"`、`` \\` ``、`\\$`，
///   `\` 写作四个反斜杠（规范给出的无歧义写法；单个 `\$` 在字符串层是未定义的转义）。
/// - 任何情况下 `%` 都写作 `%%`（避免被当作字段代码）。
/// - 换行/回车写作字符串转义 `\n`/`\r`，避免破坏 desktop 文件的行结构。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn desktop_exec_quote(path: &str) -> String {
    let needs_quotes = path.contains(DESKTOP_EXEC_RESERVED);
    let mut out = String::with_capacity(path.len() + 2);
    if needs_quotes {
        out.push('"');
    }
    for ch in path.chars() {
        match ch {
            '%' => out.push_str("%%"),
            '"' | '`' | '$' if needs_quotes => {
                out.push_str("\\\\");
                out.push(ch);
            }
            '\\' if needs_quotes => out.push_str("\\\\\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    if needs_quotes {
        out.push('"');
    }
    out
}

/// 判断 desktop 文件中第一个 `Exec=` 的值是否与期望一致（两侧均 trim，
/// 忽略 auto-launch 在无参数时留下的尾随空格）。没有 `Exec=` 视为不一致。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn autostart_exec_matches(desktop_file: &str, expected_app_path: &str) -> bool {
    desktop_file
        .lines()
        .find_map(|line| line.trim_start().strip_prefix("Exec="))
        .is_some_and(|value| value.trim() == expected_app_path.trim())
}

/// 已存在的自启动条目是否需要重写；条目不存在时永不创建（返回 false）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn autostart_refresh_needed(existing_entry: Option<&str>, expected_app_path: &str) -> bool {
    existing_entry.is_some_and(|content| !autostart_exec_matches(content, expected_app_path))
}

/// 计算写入 Linux autostart `Exec=` 的（已转义）程序路径
#[cfg(target_os = "linux")]
fn linux_autostart_app_path(current_exe: &Path) -> String {
    let appimage = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_file());
    let target =
        select_linux_launch_target(current_exe, appimage.as_deref(), &std::env::temp_dir());
    desktop_exec_quote(&target.to_string_lossy())
}

/// 若已启用的 Linux 开机自启条目指向过期路径（如旧的 AppImage 挂载点或未转义的路径），
/// 则按当前程序位置重写。条目不存在时不会创建。返回是否发生了重写。
#[cfg(target_os = "linux")]
pub fn refresh_linux_autostart_if_stale() -> Result<bool, AppError> {
    // auto-launch 内部会 `dirs::home_dir().unwrap()`，无主目录时直接跳过以免 panic
    let Some(home) = dirs::home_dir() else {
        return Ok(false);
    };
    // 与 auto-launch 0.5 写入的位置一致（硬编码 ~/.config/autostart，不读取 $XDG_CONFIG_HOME）
    let entry_path = home
        .join(".config")
        .join("autostart")
        .join("CC Switch.desktop");

    let existing = match std::fs::read_to_string(&entry_path) {
        Ok(content) => Some(content),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(AppError::io(&entry_path, e)),
    };

    let exe_path =
        std::env::current_exe().map_err(|e| AppError::Message(format!("无法获取应用路径: {e}")))?;
    let expected = linux_autostart_app_path(&exe_path);

    if !autostart_refresh_needed(existing.as_deref(), &expected) {
        return Ok(false);
    }

    enable_auto_launch()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;

    #[test]
    fn exec_prefers_appimage_when_running_from_mount() {
        let target = select_linux_launch_target(
            Path::new("/tmp/.mount_ab12/usr/bin/cc-switch"),
            Some(Path::new("/home/u/My Apps/CC Switch.AppImage")),
            Path::new("/tmp"),
        );
        assert_eq!(target, PathBuf::from("/home/u/My Apps/CC Switch.AppImage"));
        assert_eq!(
            desktop_exec_quote(&target.to_string_lossy()),
            "\"/home/u/My Apps/CC Switch.AppImage\""
        );

        // 自定义 TMPDIR 同样适用
        let target = select_linux_launch_target(
            Path::new("/var/tmp/x/.mount_QwErTy/AppRun.wrapped"),
            Some(Path::new("/opt/cc.AppImage")),
            Path::new("/var/tmp/x"),
        );
        assert_eq!(target, PathBuf::from("/opt/cc.AppImage"));
    }

    #[test]
    fn exec_ignores_appimage_when_not_running_from_mount() {
        let appimage = Some(Path::new("/home/u/cc.AppImage"));
        for exe in [
            "/usr/bin/cc-switch",
            "/tmp/cc-switch",
            "/tmp/mount_ab12/cc-switch",
            "/tmpx/.mount_ab12/cc-switch",
            "/home/u/.mount_ab12/cc-switch",
        ] {
            assert_eq!(
                select_linux_launch_target(Path::new(exe), appimage, Path::new("/tmp")),
                PathBuf::from(exe),
                "{exe} must not be replaced by APPIMAGE"
            );
        }
    }

    #[test]
    fn exec_ignores_empty_appimage() {
        let exe = Path::new("/tmp/.mount_ab12/usr/bin/cc-switch");
        assert_eq!(
            select_linux_launch_target(exe, Some(Path::new("")), Path::new("/tmp")),
            exe.to_path_buf()
        );
        assert_eq!(
            select_linux_launch_target(exe, None, Path::new("/tmp")),
            exe.to_path_buf()
        );
    }

    #[test]
    fn exec_quotes_paths_with_spaces() {
        assert_eq!(
            desktop_exec_quote("/opt/CC Switch/cc-switch"),
            "\"/opt/CC Switch/cc-switch\""
        );
        assert_eq!(desktop_exec_quote("/opt/a\tb"), "\"/opt/a\tb\"");
        assert_eq!(desktop_exec_quote("/opt/it's"), "\"/opt/it's\"");
        assert_eq!(desktop_exec_quote("/opt/(x)"), "\"/opt/(x)\"");
        assert_eq!(desktop_exec_quote("~/bin/cc"), "\"~/bin/cc\"");
    }

    #[test]
    fn exec_unquoted_simple_path() {
        assert_eq!(
            desktop_exec_quote("/usr/bin/cc-switch"),
            "/usr/bin/cc-switch"
        );
        assert_eq!(
            desktop_exec_quote("/home/u/Apps/CC_Switch-3.17.0.AppImage"),
            "/home/u/Apps/CC_Switch-3.17.0.AppImage"
        );
    }

    #[test]
    fn exec_escapes_percent() {
        assert_eq!(desktop_exec_quote("/opt/100%/cc"), "/opt/100%%/cc");
        assert_eq!(
            desktop_exec_quote("/opt/100% sure/cc"),
            "\"/opt/100%% sure/cc\""
        );
    }

    #[test]
    fn exec_escapes_quote_and_dollar() {
        // 字符串转义先于引号规则：文件中的 `\\$` → 字符串 `\$` → 参数 `$`
        assert_eq!(desktop_exec_quote("/opt/a\"b"), r#""/opt/a\\"b""#);
        assert_eq!(desktop_exec_quote("/opt/$HOME"), r#""/opt/\\$HOME""#);
        assert_eq!(desktop_exec_quote("/opt/a`b"), r#""/opt/a\\`b""#);
        // 反斜杠写作四个反斜杠
        assert_eq!(desktop_exec_quote("/opt/a\\b"), r#""/opt/a\\\\b""#);
        // 换行使用字符串转义，不破坏 desktop 文件行结构
        assert_eq!(desktop_exec_quote("/opt/a\nb"), r#""/opt/a\nb""#);
    }

    #[test]
    fn matches_ignores_trailing_space() {
        let entry = "[Desktop Entry]\nType=Application\nVersion=1.0\nName=CC Switch\n\
                     Comment=CC Switchstartup script\nExec=/usr/bin/cc-switch \n\
                     StartupNotify=false\nTerminal=false";
        assert!(autostart_exec_matches(entry, "/usr/bin/cc-switch"));
        assert!(autostart_exec_matches(entry, " /usr/bin/cc-switch "));
        assert!(!autostart_refresh_needed(Some(entry), "/usr/bin/cc-switch"));

        let quoted = "[Desktop Entry]\nExec=\"/home/u/My Apps/CC Switch.AppImage\" \n";
        assert!(autostart_exec_matches(
            quoted,
            &desktop_exec_quote("/home/u/My Apps/CC Switch.AppImage")
        ));
    }

    /// 按 Desktop Entry 规范严格解码单个 `Exec` 参数：先做字符串转义（未定义的
    /// 转义序列视为错误），再去引号，最后把 `%%` 还原为 `%`。
    fn decode_desktop_exec_arg(value: &str) -> Option<String> {
        let mut unescaped = String::new();
        let mut chars = value.chars();
        while let Some(ch) = chars.next() {
            if ch != '\\' {
                unescaped.push(ch);
                continue;
            }
            match chars.next()? {
                's' => unescaped.push(' '),
                'n' => unescaped.push('\n'),
                't' => unescaped.push('\t'),
                'r' => unescaped.push('\r'),
                '\\' => unescaped.push('\\'),
                _ => return None,
            }
        }

        let unquoted = match unescaped
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
        {
            Some(inner) => {
                let mut out = String::new();
                let mut chars = inner.chars();
                while let Some(ch) = chars.next() {
                    match ch {
                        '\\' => match chars.next()? {
                            c @ ('"' | '`' | '$' | '\\') => out.push(c),
                            _ => return None,
                        },
                        '"' | '`' | '$' => return None,
                        c => out.push(c),
                    }
                }
                out
            }
            None if unescaped.contains(DESKTOP_EXEC_RESERVED) => return None,
            None => unescaped,
        };

        Some(unquoted.replace("%%", "%"))
    }

    #[test]
    fn exec_quote_round_trips_per_spec() {
        for path in [
            "/usr/bin/cc-switch",
            "/home/u/My Apps/CC Switch.AppImage",
            "/opt/100% sure/cc",
            "/opt/a\"b",
            "/opt/$HOME/cc",
            "/opt/a`b",
            "/opt/a\\b",
            "/opt/it's (x) & y; z|w <a> ~ * ? #",
            "/opt/tab\there",
            "/opt/new\nline\rcr",
        ] {
            let encoded = desktop_exec_quote(path);
            assert!(!encoded.contains('\n') && !encoded.contains('\r'));
            assert_eq!(
                decode_desktop_exec_arg(&encoded).as_deref(),
                Some(path),
                "{path:?} encoded as {encoded:?}"
            );
        }
    }

    #[test]
    fn refresh_needed_when_exec_differs() {
        let stale = "[Desktop Entry]\nType=Application\n\
                     Exec=/tmp/.mount_ab12/usr/bin/cc-switch \nTerminal=false";
        let expected = desktop_exec_quote("/home/u/My Apps/CC Switch.AppImage");
        assert!(autostart_refresh_needed(Some(stale), &expected));

        // 未加引号的旧条目（含空格路径）同样视为过期
        let unquoted = "[Desktop Entry]\nExec=/home/u/My Apps/CC Switch.AppImage \n";
        assert!(autostart_refresh_needed(Some(unquoted), &expected));

        // 缺少 Exec 行视为损坏，需要重写
        assert!(autostart_refresh_needed(
            Some("[Desktop Entry]\n"),
            &expected
        ));

        // 条目不存在时不创建
        assert!(!autostart_refresh_needed(None, &expected));

        // 仅比较第一个 Exec=
        let two = format!("[Desktop Entry]\nExec={expected} \nExec=/other\n");
        assert!(!autostart_refresh_needed(Some(&two), &expected));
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
