import { invoke } from "@tauri-apps/api/core";

/**
 * REF-18: app-level commands used before / outside the main React tree
 * (bootstrap, database-upgrade screen, clipboard).
 */
export const systemApi = {
  /** Initialization error recorded by the backend during startup, if any. */
  async getInitError<T>(): Promise<T | null> {
    return await invoke<T | null>("get_init_error");
  },

  /** Version of an available update, or null when up to date. */
  async checkAppUpdateAvailable(): Promise<string | null> {
    return await invoke<string | null>("check_app_update_available");
  },

  async copyTextToClipboard(text: string): Promise<void> {
    await invoke("copy_text_to_clipboard", { text });
  },
};
