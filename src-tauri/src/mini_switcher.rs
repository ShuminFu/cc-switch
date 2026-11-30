//! Mini switcher window and its global hotkey (CCS-729).
//!
//! A configurable global hotkey (`miniSwitcherHotkey` in settings.json, off
//! by default) toggles a small always-on-top window that renders a subset of
//! the command palette: quick provider switching (pinned / recent first,
//! with health dots), "apply profile to all apps" and the proxy toggle.
//!
//! A hotkey is validated before it is saved: it must parse, carry a real
//! modifier, not be one of the app's own shortcuts (mirrors
//! `src/lib/shortcuts.ts`) or a reserved system combo (mirrors
//! `RESERVED_HOTKEYS` in `src/lib/hotkey.ts`), and the OS must accept the
//! registration (another application may hold it). On any failure the
//! previous hotkey stays registered.

use std::str::FromStr;

use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::error::AppError;

pub const WINDOW_LABEL: &str = "mini-switcher";
const WINDOW_URL: &str = "index.html?window=mini-switcher";

/// The app's own window shortcuts (`src/lib/shortcuts.ts`, modifier combos).
pub const APP_SHORTCUT_HOTKEYS: &[&str] = &[
    "CmdOrCtrl+K",
    "CmdOrCtrl+Shift+F",
    "CmdOrCtrl+,",
    "CmdOrCtrl+F",
];

/// System combos a global hotkey must never take (`src/lib/hotkey.ts`).
pub const RESERVED_HOTKEYS: &[&str] = &[
    "CmdOrCtrl+Q",
    "CmdOrCtrl+W",
    "CmdOrCtrl+C",
    "CmdOrCtrl+V",
    "CmdOrCtrl+X",
    "CmdOrCtrl+Z",
    "CmdOrCtrl+A",
    "CmdOrCtrl+S",
    "CmdOrCtrl+Tab",
    "Alt+Tab",
    "Alt+F4",
    "Alt+Space",
];

/// Why a hotkey was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HotkeyConflict {
    Invalid,
    NeedsModifier,
    /// One of the app's own shortcuts.
    App {
        hotkey: String,
    },
    /// A reserved system combo.
    Reserved {
        hotkey: String,
    },
    /// The OS refused the registration (usually another application).
    InUse {
        message: String,
    },
}

impl std::fmt::Display for HotkeyConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid => write!(f, "invalid hotkey"),
            Self::NeedsModifier => write!(f, "the hotkey needs Ctrl/Cmd, Alt or Super"),
            Self::App { hotkey } => write!(f, "{hotkey} is already a CC Switch shortcut"),
            Self::Reserved { hotkey } => write!(f, "{hotkey} is reserved by the system"),
            Self::InUse { message } => write!(f, "the hotkey is not available: {message}"),
        }
    }
}

const MODIFIER_ORDER: [&str; 4] = ["CmdOrCtrl", "Alt", "Shift", "Super"];

/// Canonical accelerator (`CmdOrCtrl+Alt+Shift+Super+Key`), or `None` when a
/// part is not understood.
pub fn normalize_hotkey(accelerator: &str) -> Option<String> {
    let parts: Vec<&str> = accelerator
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let (key, mods) = parts.split_last()?;
    let mut present = [false; 4];
    for m in mods {
        let index = match m.to_ascii_lowercase().as_str() {
            "cmdorctrl" | "commandorcontrol" | "ctrl" | "control" | "cmd" | "command" => 0,
            "alt" | "option" => 1,
            "shift" => 2,
            "super" | "meta" => 3,
            _ => return None,
        };
        present[index] = true;
    }
    // "k" -> "K", "space" -> "Space"; mixed case ("PageUp") is kept.
    let key = if key.chars().count() == 1 {
        key.to_uppercase()
    } else if key.chars().all(|c| !c.is_ascii_uppercase()) {
        let mut chars = key.chars();
        chars
            .next()
            .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
            .unwrap_or_default()
    } else {
        key.to_string()
    };
    let mut out: Vec<String> = MODIFIER_ORDER
        .iter()
        .zip(present)
        .filter(|(_, on)| *on)
        .map(|(m, _)| m.to_string())
        .collect();
    out.push(key);
    Some(out.join("+"))
}

/// Static checks (no OS registration). Returns the canonical accelerator.
pub fn check_hotkey(accelerator: &str) -> Result<String, HotkeyConflict> {
    let normalized = normalize_hotkey(accelerator).ok_or(HotkeyConflict::Invalid)?;
    if Shortcut::from_str(&normalized).is_err() {
        return Err(HotkeyConflict::Invalid);
    }
    let has_modifier = ["CmdOrCtrl+", "Alt+", "Super+"]
        .iter()
        .any(|m| normalized.contains(m));
    if !has_modifier {
        return Err(HotkeyConflict::NeedsModifier);
    }
    let same = |list: &[&str]| {
        list.iter()
            .find(|h| normalize_hotkey(h).as_deref() == Some(normalized.as_str()))
            .map(|h| h.to_string())
    };
    if let Some(hotkey) = same(APP_SHORTCUT_HOTKEYS) {
        return Err(HotkeyConflict::App { hotkey });
    }
    if let Some(hotkey) = same(RESERVED_HOTKEYS) {
        return Err(HotkeyConflict::Reserved { hotkey });
    }
    Ok(normalized)
}

/// The plugin, with a handler that toggles the window on key press.
pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                toggle_window(app);
            }
        })
        .build()
}

/// Registers the saved hotkey at start-up (errors are logged: a hotkey
/// taken by another application must not block start-up).
pub fn register_saved_hotkey(app: &AppHandle) {
    let Some(hotkey) = crate::settings::get_settings().mini_switcher_hotkey else {
        return;
    };
    match check_hotkey(&hotkey) {
        Ok(normalized) => {
            if let Err(e) = register(app, &normalized) {
                log::warn!("[MiniSwitcher] registering {normalized} failed: {e}");
            }
        }
        Err(e) => log::warn!("[MiniSwitcher] saved hotkey {hotkey} refused: {e}"),
    }
}

fn register(app: &AppHandle, accelerator: &str) -> Result<(), HotkeyConflict> {
    let shortcut = Shortcut::from_str(accelerator).map_err(|_| HotkeyConflict::Invalid)?;
    app.global_shortcut()
        .register(shortcut)
        .map_err(|e| HotkeyConflict::InUse {
            message: e.to_string(),
        })
}

fn unregister(app: &AppHandle, accelerator: &str) {
    if let Ok(shortcut) = Shortcut::from_str(accelerator) {
        if let Err(e) = app.global_shortcut().unregister(shortcut) {
            log::debug!("[MiniSwitcher] unregistering {accelerator} failed: {e}");
        }
    }
}

/// Changes the hotkey (`None` turns it off). The new one is registered
/// before the old one is released and the setting saved, so a refused
/// hotkey leaves everything as it was.
pub fn set_hotkey(app: &AppHandle, hotkey: Option<&str>) -> Result<Option<String>, AppError> {
    let previous = crate::settings::get_settings().mini_switcher_hotkey;
    let next = match hotkey.map(str::trim).filter(|h| !h.is_empty()) {
        Some(raw) => Some(check_hotkey(raw).map_err(conflict_error)?),
        None => None,
    };
    if next == previous {
        return Ok(next);
    }
    if let Some(next) = &next {
        register(app, next).map_err(conflict_error)?;
    }
    if let Some(previous) = &previous {
        unregister(app, previous);
    }
    let mut patch = serde_json::Map::new();
    patch.insert(
        "miniSwitcherHotkey".to_string(),
        next.clone()
            .map(serde_json::Value::String)
            .unwrap_or(serde_json::Value::Null),
    );
    if let Err(e) = crate::settings::patch_settings(&patch, |merged, _| merged) {
        // Roll back so the registered hotkey matches the saved one.
        if let Some(next) = &next {
            unregister(app, next);
        }
        if let Some(previous) = &previous {
            let _ = register(app, previous);
        }
        return Err(e);
    }
    Ok(next)
}

/// Errors carry the conflict as JSON so the UI can name it.
fn conflict_error(conflict: HotkeyConflict) -> AppError {
    AppError::InvalidInput(
        serde_json::to_string(&conflict).unwrap_or_else(|_| conflict.to_string()),
    )
}

/// Shows the window (creating it on first use) or hides it when visible.
pub fn toggle_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
        } else {
            let _ = window.center();
            let _ = window.show();
            let _ = window.set_focus();
        }
        return;
    }
    if let Err(e) = show_window(app) {
        log::error!("[MiniSwitcher] opening the window failed: {e}");
    }
}

/// Shows (and creates if needed) the window.
pub fn show_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        window.center()?;
        window.show()?;
        return window.set_focus();
    }
    let window = WebviewWindowBuilder::new(app, WINDOW_LABEL, WebviewUrl::App(WINDOW_URL.into()))
        .title("CC Switch")
        .inner_size(460.0, 440.0)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .center()
        .focused(true)
        .visible(true)
        .build()?;
    let handle = window.clone();
    window.on_window_event(move |event| {
        // A palette closes when it loses focus.
        if let tauri::WindowEvent::Focused(false) = event {
            let _ = handle.hide();
        }
    });
    Ok(())
}

/// Hides the window (Escape / after an action).
pub fn hide_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        let _ = window.hide();
    }
}

#[cfg(test)]
mod tests;
