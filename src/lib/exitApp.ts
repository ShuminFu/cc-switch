import { getCurrentWindow } from "@tauri-apps/api/window";
import { exit } from "@tauri-apps/plugin-process";

/**
 * Exit the app via plugin-process. If exit is rejected (e.g. the
 * `process:allow-exit` capability is missing), fall back to closing the main
 * window instead of failing silently.
 *
 * Known limitation of the fallback: close() goes through the backend
 * CloseRequested handler (src-tauri/src/lib.rs), so with
 * `minimize_to_tray_on_close` enabled it only hides the window into the tray
 * and the process keeps running. There is no backend command that exits
 * (`restart_app` restarts), and `destroy()` would not help either: with no
 * live window the runtime's code-less ExitRequested is prevented to keep the
 * tray alive. `process:allow-exit` is granted in capabilities/default.json
 * (guarded by tests/config/tauriCapabilities.test.ts), so the fallback is a
 * last resort only.
 *
 * Returns only when exiting failed; callers must not continue normal startup.
 */
export async function exitApp(code = 0): Promise<void> {
  try {
    await exit(code);
  } catch (exitError) {
    console.error("[exitApp] exit() failed, closing window instead", exitError);
    try {
      await getCurrentWindow().close();
    } catch (closeError) {
      console.error("[exitApp] closing window failed", closeError);
    }
  }
}
