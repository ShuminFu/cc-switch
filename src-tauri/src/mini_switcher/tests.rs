use super::*;

#[test]
fn normalizes_modifier_order_and_aliases() {
    assert_eq!(
        normalize_hotkey("shift+ctrl+space").as_deref(),
        Some("CmdOrCtrl+Shift+Space")
    );
    assert_eq!(
        normalize_hotkey("Option + Command + k").as_deref(),
        Some("CmdOrCtrl+Alt+K")
    );
    assert_eq!(normalize_hotkey("Hyper+K"), None);
    assert_eq!(normalize_hotkey(""), None);
}

#[test]
fn accepts_a_free_modifier_combo() {
    assert_eq!(
        check_hotkey("CmdOrCtrl+Shift+Space"),
        Ok("CmdOrCtrl+Shift+Space".to_string())
    );
    assert_eq!(check_hotkey("Alt+Shift+P"), Ok("Alt+Shift+P".to_string()));
}

#[test]
fn rejects_invalid_and_modifierless_hotkeys() {
    assert_eq!(check_hotkey("CmdOrCtrl+"), Err(HotkeyConflict::Invalid));
    assert_eq!(
        check_hotkey("CmdOrCtrl+NotAKey"),
        Err(HotkeyConflict::Invalid)
    );
    assert_eq!(check_hotkey("Shift+K"), Err(HotkeyConflict::NeedsModifier));
    assert_eq!(check_hotkey("F5"), Err(HotkeyConflict::NeedsModifier));
}

#[test]
fn rejects_the_apps_own_shortcuts() {
    assert_eq!(
        check_hotkey("ctrl+k"),
        Err(HotkeyConflict::App {
            hotkey: "CmdOrCtrl+K".to_string()
        })
    );
    assert_eq!(
        check_hotkey("Shift+CmdOrCtrl+F"),
        Err(HotkeyConflict::App {
            hotkey: "CmdOrCtrl+Shift+F".to_string()
        })
    );
}

#[test]
fn rejects_reserved_system_combos() {
    assert_eq!(
        check_hotkey("Alt+F4"),
        Err(HotkeyConflict::Reserved {
            hotkey: "Alt+F4".to_string()
        })
    );
    assert_eq!(
        check_hotkey("cmd+q"),
        Err(HotkeyConflict::Reserved {
            hotkey: "CmdOrCtrl+Q".to_string()
        })
    );
}

#[test]
fn every_listed_hotkey_parses() {
    for hotkey in APP_SHORTCUT_HOTKEYS.iter().chain(RESERVED_HOTKEYS) {
        let normalized = normalize_hotkey(hotkey).unwrap();
        assert!(
            Shortcut::from_str(&normalized).is_ok(),
            "{hotkey} must be a valid accelerator"
        );
    }
}

#[test]
fn conflicts_serialize_for_the_ui() {
    let value = serde_json::to_value(HotkeyConflict::App {
        hotkey: "CmdOrCtrl+K".to_string(),
    })
    .unwrap();
    assert_eq!(value["kind"], "app");
    assert_eq!(value["hotkey"], "CmdOrCtrl+K");
    let value = serde_json::to_value(HotkeyConflict::InUse {
        message: "x".to_string(),
    })
    .unwrap();
    assert_eq!(value["kind"], "inUse");
}

/// CCS-1404: the accelerator the nightly e2e hotkey smoke test registers
/// passes the static checks unchanged.
#[test]
fn nightly_smoke_hotkey_is_accepted_as_is() {
    assert_eq!(
        check_hotkey("CmdOrCtrl+Alt+Shift+F12").as_deref(),
        Ok("CmdOrCtrl+Alt+Shift+F12")
    );
}
