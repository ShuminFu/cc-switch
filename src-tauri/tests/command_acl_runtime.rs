//! PLAT-14 runtime check: with the app manifest declared, Tauri's ACL lets the main
//! window invoke granted commands and rejects commands that are not declared.

use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::WebviewWindowBuilder;

#[tauri::command]
fn get_settings() -> u32 {
    1
}

#[tauri::command]
fn open_external() -> u32 {
    2
}

#[tauri::command]
fn not_declared_anywhere() -> u32 {
    3
}

fn request(cmd: &str) -> InvokeRequest {
    InvokeRequest {
        cmd: cmd.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        // The app's own origin: `tauri://localhost`, served as
        // `http://tauri.localhost` on Windows (WebView2 custom protocols).
        url: if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        }
        .parse()
        .unwrap(),
        body: InvokeBody::default(),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_string(),
    }
}

#[test]
fn granted_commands_pass_and_undeclared_commands_are_denied() {
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            get_settings,
            open_external,
            not_declared_anywhere
        ])
        .build(tauri::generate_context!())
        .expect("build mock app");
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("main window");

    let regular = get_ipc_response(&webview, request("get_settings"));
    assert!(regular.is_ok(), "regular command denied: {regular:?}");
    let risky = get_ipc_response(&webview, request("open_external"));
    assert!(risky.is_ok(), "high-risk command denied: {risky:?}");
    let undeclared = get_ipc_response(&webview, request("not_declared_anywhere"));
    assert!(undeclared.is_err(), "undeclared command was allowed");
}
