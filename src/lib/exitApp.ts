import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { exit } from "@tauri-apps/plugin-process";

/**
 * Exit the app via plugin-process. If exit is rejected (e.g. the
 * `process:allow-exit` capability is missing), fall back to the backend
 * `exit_app` command, which calls `AppHandle::exit(code)` and runs the same
 * cleanup as the tray "Quit" item. Only if that also fails is the main window
 * closed as a last resort.
 *
 * Known limitation of the last resort: close() goes through the backend
 * CloseRequested handler (src-tauri/src/bootstrap/window.rs), so with
 * `minimize_to_tray_on_close` enabled it only hides the window into the tray
 * and the process keeps running.
 *
 * Returns only when exiting failed; callers must not continue normal startup.
 */
export async function exitApp(code = 0): Promise<void> {
  try {
    await exit(code);
    return;
  } catch (exitError) {
    console.error("[exitApp] exit() failed, trying exit_app", exitError);
  }
  try {
    await invoke("exit_app", { code });
    return;
  } catch (commandError) {
    console.error(
      "[exitApp] exit_app failed, closing window instead",
      commandError,
    );
  }
  try {
    await getCurrentWindow().close();
  } catch (closeError) {
    console.error("[exitApp] closing window failed", closeError);
  }
}
