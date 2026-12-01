//! AX-03: optional system-wide shortcut that brings the window up with the
//! command palette open.
//!
//! The shortcut is off by default. `set_palette_hotkey` registers it with
//! the OS before it is saved, so a combination another app already owns is
//! reported (`hotkey.conflict`) instead of being stored and silently doing
//! nothing; the previous shortcut stays active in that case. At start-up the
//! saved shortcut is registered again and a failure is kept for
//! `get_palette_hotkey_status`, which the settings page shows.
//!
//! On press the main window is shown and focused and `palette-hotkey` is
//! emitted with whether the window was visible before; the UI opens the
//! palette and hides the window again after the action if it was hidden.

use std::str::FromStr;
use std::sync::Mutex;

use serde::Serialize;

use crate::error::AppError;

/// Event emitted to the main window when the shortcut is pressed.
pub const PALETTE_HOTKEY_EVENT: &str = "palette-hotkey";

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct PaletteHotkeyStatus {
    /// Saved shortcut (`None` = off).
    pub shortcut: Option<String>,
    /// Whether the OS accepted it.
    pub registered: bool,
    /// Why it could not be registered (start-up or last change).
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaletteHotkeyPayload {
    pub was_visible: bool,
}

/// What the OS side does; the Tauri plugin in the app, a fake in tests.
pub trait HotkeyBackend {
    fn register(&self, shortcut: &str) -> Result<(), String>;
    fn unregister(&self, shortcut: &str) -> Result<(), String>;
}

static STATUS: Mutex<PaletteHotkeyStatus> = Mutex::new(PaletteHotkeyStatus {
    shortcut: None,
    registered: false,
    error: None,
});

fn set_status(status: PaletteHotkeyStatus) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = status;
}

pub fn status() -> PaletteHotkeyStatus {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn invalid(shortcut: &str) -> AppError {
    AppError::localized(
        "hotkey.invalid",
        format!("无法识别的快捷键：{shortcut}"),
        format!("Unrecognised shortcut: {shortcut}"),
    )
}

fn conflict(shortcut: &str, detail: &str) -> AppError {
    AppError::localized(
        "hotkey.conflict",
        format!("快捷键 {shortcut} 无法注册，可能已被其他应用占用（{detail}）"),
        format!(
            "{shortcut} could not be registered; another application may be using it ({detail})"
        ),
    )
}

/// Parse and normalise a shortcut (`CmdOrCtrl+Shift+K` style). A shortcut
/// needs at least one modifier other than Shift, so plain typing is never
/// swallowed system-wide.
pub fn normalize(shortcut: &str) -> Result<String, AppError> {
    let trimmed = shortcut.trim();
    let parsed =
        tauri_plugin_global_shortcut::Shortcut::from_str(trimmed).map_err(|_| invalid(trimmed))?;
    use tauri_plugin_global_shortcut::Modifiers;
    let strong = Modifiers::CONTROL | Modifiers::SUPER | Modifiers::ALT;
    if !parsed.mods.intersects(strong) {
        return Err(invalid(trimmed));
    }
    Ok(trimmed.to_string())
}

/// Swap `previous` for `next` on the backend. On failure the previous
/// shortcut is registered again and the error says why.
pub fn apply(
    backend: &dyn HotkeyBackend,
    previous: Option<&str>,
    next: Option<&str>,
) -> Result<(), AppError> {
    if previous == next {
        if let Some(shortcut) = next {
            // Re-registering the same shortcut (e.g. after a start-up failure).
            let _ = backend.unregister(shortcut);
            return backend
                .register(shortcut)
                .map_err(|e| conflict(shortcut, &e));
        }
        return Ok(());
    }
    if let Some(old) = previous {
        let _ = backend.unregister(old);
    }
    if let Some(shortcut) = next {
        if let Err(e) = backend.register(shortcut) {
            if let Some(old) = previous {
                let _ = backend.register(old);
            }
            return Err(conflict(shortcut, &e));
        }
    }
    Ok(())
}

/// Change the shortcut: register, then save. `None` turns it off.
pub fn change(
    backend: &dyn HotkeyBackend,
    next: Option<String>,
) -> Result<PaletteHotkeyStatus, AppError> {
    let next = match next.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(s) => Some(normalize(s)?),
    };
    let saved = crate::settings::get_settings().palette_hotkey;
    let current = status();
    // Only unregister what is actually registered.
    let previous = if current.registered {
        saved.as_deref()
    } else {
        None
    };
    if let Err(e) = apply(backend, previous, next.as_deref()) {
        set_status(PaletteHotkeyStatus {
            error: Some(e.to_string()),
            ..current
        });
        return Err(e);
    }
    crate::settings::set_palette_hotkey(next.clone())?;
    let status = PaletteHotkeyStatus {
        registered: next.is_some(),
        shortcut: next,
        error: None,
    };
    set_status(status.clone());
    Ok(status)
}

/// Register the saved shortcut at start-up; failures are kept for the UI.
pub fn register_saved(backend: &dyn HotkeyBackend) {
    let Some(shortcut) = crate::settings::get_settings().palette_hotkey else {
        return;
    };
    let result = normalize(&shortcut).and_then(|s| apply(backend, None, Some(&s)));
    if let Err(e) = &result {
        log::warn!("palette hotkey {shortcut} not registered: {e}");
    }
    set_status(PaletteHotkeyStatus {
        registered: result.is_ok(),
        error: result.err().map(|e| e.to_string()),
        shortcut: Some(shortcut),
    });
}

/// The Tauri global-shortcut plugin as a [`HotkeyBackend`].
pub struct PluginBackend<'a, R: tauri::Runtime>(pub &'a tauri::AppHandle<R>);

impl<R: tauri::Runtime> HotkeyBackend for PluginBackend<'_, R> {
    fn register(&self, shortcut: &str) -> Result<(), String> {
        use tauri_plugin_global_shortcut::GlobalShortcutExt;
        self.0
            .global_shortcut()
            .register(shortcut)
            .map_err(|e| e.to_string())
    }

    fn unregister(&self, shortcut: &str) -> Result<(), String> {
        use tauri_plugin_global_shortcut::GlobalShortcutExt;
        self.0
            .global_shortcut()
            .unregister(shortcut)
            .map_err(|e| e.to_string())
    }
}

/// The plugin, with the press handler that brings the palette up.
pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    use tauri::{Emitter, Manager};
    use tauri_plugin_global_shortcut::ShortcutState;
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            if crate::lightweight::is_lightweight_mode() {
                if let Err(e) = crate::lightweight::exit_lightweight_mode(app) {
                    log::error!("palette hotkey: leaving lightweight mode failed: {e}");
                }
            }
            let Some(window) = app.get_webview_window("main") else {
                return;
            };
            let was_visible =
                window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false);
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            let _ = app.emit_to(
                "main",
                PALETTE_HOTKEY_EVENT,
                PaletteHotkeyPayload { was_visible },
            );
        })
        .build()
}

#[tauri::command]
pub async fn get_palette_hotkey_status() -> Result<PaletteHotkeyStatus, AppError> {
    Ok(status())
}

#[tauri::command]
pub async fn set_palette_hotkey(
    app: tauri::AppHandle,
    shortcut: Option<String>,
) -> Result<PaletteHotkeyStatus, AppError> {
    change(&PluginBackend(&app), shortcut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashSet;

    /// Fake OS: `taken` shortcuts belong to another application.
    #[derive(Default)]
    struct FakeOs {
        taken: HashSet<String>,
        ours: RefCell<HashSet<String>>,
    }

    impl HotkeyBackend for FakeOs {
        fn register(&self, shortcut: &str) -> Result<(), String> {
            if self.taken.contains(shortcut) {
                return Err("HotKey already registered".into());
            }
            self.ours.borrow_mut().insert(shortcut.to_string());
            Ok(())
        }
        fn unregister(&self, shortcut: &str) -> Result<(), String> {
            self.ours.borrow_mut().remove(shortcut);
            Ok(())
        }
    }

    #[test]
    fn normalize_accepts_modifier_chords_only() {
        assert_eq!(
            normalize(" CmdOrCtrl+Shift+K ").unwrap(),
            "CmdOrCtrl+Shift+K"
        );
        assert!(normalize("Alt+Space").is_ok());
        for bad in ["K", "Shift+K", "Ctrl+Nope", ""] {
            let err = normalize(bad).unwrap_err();
            assert_eq!(err.code(), "hotkey.invalid", "{bad}");
        }
    }

    #[test]
    fn a_taken_shortcut_is_reported_and_the_old_one_kept() {
        let os = FakeOs {
            taken: ["Ctrl+Alt+K".to_string()].into(),
            ..Default::default()
        };
        apply(&os, None, Some("Ctrl+Shift+K")).unwrap();
        let err = apply(&os, Some("Ctrl+Shift+K"), Some("Ctrl+Alt+K")).unwrap_err();
        assert_eq!(err.code(), "hotkey.conflict");
        assert!(err.to_string().contains("Ctrl+Alt+K"));
        assert!(os.ours.borrow().contains("Ctrl+Shift+K"));
        assert!(!os.ours.borrow().contains("Ctrl+Alt+K"));
    }

    #[test]
    fn switching_and_turning_off_release_the_old_shortcut() {
        let os = FakeOs::default();
        apply(&os, None, Some("Ctrl+Shift+K")).unwrap();
        apply(&os, Some("Ctrl+Shift+K"), Some("Alt+Space")).unwrap();
        assert_eq!(*os.ours.borrow(), HashSet::from(["Alt+Space".to_string()]));
        apply(&os, Some("Alt+Space"), None).unwrap();
        assert!(os.ours.borrow().is_empty());
    }

    #[test]
    fn reapplying_a_failed_shortcut_retries_the_registration() {
        let os = FakeOs {
            taken: ["Ctrl+Shift+K".to_string()].into(),
            ..Default::default()
        };
        let err = apply(&os, Some("Ctrl+Shift+K"), Some("Ctrl+Shift+K")).unwrap_err();
        assert_eq!(err.code(), "hotkey.conflict");
    }
}
