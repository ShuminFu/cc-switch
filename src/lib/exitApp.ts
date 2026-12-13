import { getCurrentWindow } from "@tauri-apps/api/window";
import { exit } from "@tauri-apps/plugin-process";

/**
 * Exit the app via plugin-process. If exit is rejected (e.g. the
 * `process:allow-exit` capability is missing), fall back to closing the main
 * window instead of failing silently.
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
