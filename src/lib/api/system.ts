import { typedInvoke } from "./commands";

/** Error the backend recorded while loading config at startup. */
export interface InitErrorPayload {
  kind?: string;
  [key: string]: unknown;
}

/** App-shell commands used before / outside the main app (CCS-214). */
export const systemApi = {
  /** Startup config-load error, if any (queried early to avoid event races). */
  async getInitError(): Promise<InitErrorPayload | null> {
    return typedInvoke("get_init_error");
  },

  /** Version of an available app update, or null. */
  async checkAppUpdateAvailable(): Promise<string | null> {
    return typedInvoke("check_app_update_available");
  },

  /** Sync the native window theme ("light" | "dark" | "system"). */
  async setWindowTheme(theme: string): Promise<void> {
    await typedInvoke("set_window_theme", { theme });
  },

  /** Write text to the clipboard through the backend (works on Linux). */
  async copyTextToClipboard(text: string): Promise<void> {
    await typedInvoke("copy_text_to_clipboard", { text });
  },
};
