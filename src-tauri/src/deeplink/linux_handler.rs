//! Linux `ccswitch://` handler registration.
//!
//! tauri-plugin-deep-link registers the scheme by writing
//! `<data_dir>/applications/<bin>-handler.desktop` with
//! `Exec="<$APPIMAGE or current_exe>" %u` and running `update-desktop-database`
//! and `xdg-mime`. Release AppImages are versioned
//! (`CC-Switch-<version>-Linux-<arch>.AppImage`), so after a manual download of
//! a new version (or moving/deleting the old file) an existing handler points
//! at a missing binary and deep links stop working. We therefore re-register
//! whenever the handler is missing or stale, and skip the (process-spawning)
//! registration when it is already up to date.

use std::ffi::OsString;
use std::path::PathBuf;

use tauri::Manager;
use tauri_plugin_deep_link::DeepLinkExt;

/// The scheme configured in `tauri.conf.json` (`plugins.deep-link.desktop.schemes`).
const DEEP_LINK_SCHEME: &str = "ccswitch";

/// Decide whether the `.desktop` handler must be (re-)registered.
///
/// `existing` is the raw content of the handler file (`None` when missing or
/// unreadable). The text is scanned line by line inside the `[Desktop Entry]`
/// group: the first `Exec=` value (trimmed) must equal `expected_exec`, and the
/// `;`-separated `MimeType=` list must contain `mime_type`.
///
/// The raw text is compared on purpose: rust-ini strips double quotes, so the
/// plugin's own quoted `Exec="..." %u` line would never match after parsing.
pub(crate) fn linux_handler_needs_registration(
    existing: Option<&str>,
    expected_exec: &str,
    mime_type: &str,
) -> bool {
    let Some(content) = existing else {
        return true;
    };

    let mut in_desktop_entry = false;
    let mut exec: Option<&str> = None;
    let mut has_mime = false;

    for raw_line in content.lines() {
        // `lines()` keeps a trailing `\r` on CRLF files; `trim` removes it.
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Exec" if exec.is_none() => exec = Some(value.trim()),
            "MimeType" if value.split(';').map(str::trim).any(|m| m == mime_type) => {
                has_mime = true;
            }
            _ => {}
        }
    }

    exec != Some(expected_exec) || !has_mime
}

/// What the deep-link plugin would write for the current process.
struct HandlerTarget {
    path: PathBuf,
    expected_exec: String,
    mime_type: String,
}

/// Mirror the plugin's choice of binary and file location exactly
/// (tauri-plugin-deep-link `register()` on Linux). `APPIMAGE` is deliberately
/// not validated here: anything that differs from the plugin would make every
/// launch re-register.
fn handler_target(app: &tauri::AppHandle) -> Result<HandlerTarget, String> {
    let bin =
        tauri::utils::platform::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let file_name = bin
        .file_name()
        .ok_or_else(|| format!("current_exe has no file name: {}", bin.display()))?
        .to_string_lossy()
        .to_string();
    let exec: OsString = app
        .env()
        .appimage
        .clone()
        .unwrap_or_else(|| bin.clone().into_os_string());
    let data_dir = app
        .path()
        .data_dir()
        .map_err(|e| format!("data_dir unavailable: {e}"))?;

    Ok(HandlerTarget {
        path: data_dir
            .join("applications")
            .join(format!("{file_name}-handler.desktop")),
        expected_exec: format!("\"{}\" %u", exec.to_string_lossy()),
        mime_type: format!("x-scheme-handler/{DEEP_LINK_SCHEME}"),
    })
}

/// Check the handler and re-register it when missing or stale.
///
/// Blocking (file I/O plus `update-desktop-database`/`xdg-mime` when
/// registering): call it off the main thread.
pub(crate) fn ensure_linux_handler_registered(app: &tauri::AppHandle) {
    let target = match handler_target(app) {
        Ok(target) => target,
        Err(e) => {
            log::warn!("⊘ Cannot determine Linux deep link handler path: {e}");
            return;
        }
    };

    let existing = std::fs::read(&target.path)
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());

    if !linux_handler_needs_registration(
        existing.as_deref(),
        &target.expected_exec,
        &target.mime_type,
    ) {
        log::info!(
            "⊘ Deep link handler is up to date, skipping registration: {}",
            target.path.display()
        );
        return;
    }

    let reason = if existing.is_some() {
        "stale"
    } else {
        "missing"
    };
    match app.deep_link().register_all() {
        Ok(()) => log::info!(
            "✓ Deep link schemes registered (Linux, handler was {reason}): {}",
            target.path.display()
        ),
        Err(e) => log::error!("✗ Failed to register deep link schemes: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::linux_handler_needs_registration;

    const MIME: &str = "x-scheme-handler/ccswitch";
    const EXEC: &str = "\"/opt/My Apps/CC-Switch.AppImage\" %u";

    /// Same text as tauri-plugin-deep-link 2.4.7 `src/template.desktop`.
    fn render_plugin_template(name: &str, qualified_exec: &str, mime_type: &str) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec={qualified_exec}\nTerminal=false\nMimeType={mime_type}\nNoDisplay=true\n"
        )
    }

    #[test]
    fn needs_registration_when_file_missing() {
        assert!(linux_handler_needs_registration(None, EXEC, MIME));
    }

    #[test]
    fn needs_registration_when_exec_points_to_old_appimage() {
        let old = render_plugin_template(
            "CC Switch",
            "\"/home/u/Downloads/CC-Switch-3.16.0-Linux-x86_64.AppImage\" %u",
            MIME,
        );
        let expected = "\"/home/u/Downloads/CC-Switch-3.17.0-Linux-x86_64.AppImage\" %u";
        assert!(linux_handler_needs_registration(Some(&old), expected, MIME));
    }

    #[test]
    fn no_registration_for_plugin_template_output() {
        let file = render_plugin_template("CC Switch", EXEC, MIME);
        assert!(!linux_handler_needs_registration(Some(&file), EXEC, MIME));
    }

    #[test]
    fn no_registration_when_mime_list_has_other_schemes() {
        // What the plugin writes after merging an existing MimeType list.
        let file = render_plugin_template(
            "CC Switch",
            EXEC,
            "x-scheme-handler/ccswitch;x-scheme-handler/other;",
        );
        assert!(!linux_handler_needs_registration(Some(&file), EXEC, MIME));
    }

    #[test]
    fn needs_registration_when_exec_line_missing() {
        let file = "[Desktop Entry]\nType=Application\nName=CC Switch\nMimeType=x-scheme-handler/ccswitch\n";
        assert!(linux_handler_needs_registration(Some(file), EXEC, MIME));
    }

    #[test]
    fn needs_registration_when_mime_missing() {
        let file = render_plugin_template("CC Switch", EXEC, "x-scheme-handler/other");
        assert!(linux_handler_needs_registration(Some(&file), EXEC, MIME));

        let no_mime_line =
            "[Desktop Entry]\nType=Application\nExec=\"/opt/My Apps/CC-Switch.AppImage\" %u\n";
        assert!(linux_handler_needs_registration(
            Some(no_mime_line),
            EXEC,
            MIME
        ));
    }

    #[test]
    fn needs_registration_when_exec_is_unquoted() {
        // rust-ini style output without quotes no longer matches the plugin.
        let file = render_plugin_template("CC Switch", "/opt/My Apps/CC-Switch.AppImage %u", MIME);
        assert!(linux_handler_needs_registration(Some(&file), EXEC, MIME));
    }

    #[test]
    fn tolerates_crlf_and_surrounding_whitespace() {
        let file = "\r\n  [Desktop Entry]  \r\nType=Application\r\n  Exec = \"/opt/My Apps/CC-Switch.AppImage\" %u  \r\nMimeType= x-scheme-handler/other ; x-scheme-handler/ccswitch ;\r\n";
        assert!(!linux_handler_needs_registration(Some(file), EXEC, MIME));
    }

    #[test]
    fn only_desktop_entry_group_is_considered() {
        // Exec/MimeType in another group must not satisfy the check...
        let other_group_only = "[Desktop Action open]\nExec=\"/opt/My Apps/CC-Switch.AppImage\" %u\nMimeType=x-scheme-handler/ccswitch\n";
        assert!(linux_handler_needs_registration(
            Some(other_group_only),
            EXEC,
            MIME
        ));

        // ...and must not override the first Exec of [Desktop Entry].
        let file = format!(
            "{}\n[Desktop Action open]\nExec=\"/somewhere/else\" %u\n",
            render_plugin_template("CC Switch", EXEC, MIME)
        );
        assert!(!linux_handler_needs_registration(Some(&file), EXEC, MIME));
    }

    #[test]
    fn first_exec_line_wins() {
        let file = "[Desktop Entry]\nExec=\"/old/CC-Switch.AppImage\" %u\nExec=\"/opt/My Apps/CC-Switch.AppImage\" %u\nMimeType=x-scheme-handler/ccswitch\n";
        assert!(linux_handler_needs_registration(Some(file), EXEC, MIME));
    }
}
