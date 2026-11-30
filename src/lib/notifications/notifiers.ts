import { toast } from "sonner";
import type { AppNotification, Notifier } from "./service";

/**
 * OS notification through tauri-plugin-notification. The plugin is loaded
 * on first use so it stays out of the startup bundle; permission is asked
 * once and a refusal makes every later call fall back.
 */
export function createDesktopNotifier(): Notifier {
  let permission: Promise<boolean> | null = null;

  const ensurePermission = async () => {
    const plugin = await import("@tauri-apps/plugin-notification");
    if (await plugin.isPermissionGranted()) return true;
    return (await plugin.requestPermission()) === "granted";
  };

  return {
    async notify({ title, body }: AppNotification) {
      try {
        permission ??= ensurePermission();
        if (!(await permission)) return false;
        const plugin = await import("@tauri-apps/plugin-notification");
        plugin.sendNotification({ title, body });
        return true;
      } catch {
        // Not running in Tauri, or the plugin is unavailable.
        permission = null;
        return false;
      }
    },
  };
}

/** In-app fallback: the notification as a toast. */
export const toastNotifier: Notifier = {
  async notify({ title, body }: AppNotification) {
    toast.info(title, { description: body, duration: 8000 });
    return true;
  },
};
