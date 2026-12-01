import type { NotificationEvent, NotificationSettings } from "@/types";

/**
 * Desktop notifications (CCS-727).
 *
 * The service decides *whether* to notify (per-event setting, duplicate
 * suppression); a `Notifier` decides *how*. The desktop notifier uses
 * tauri-plugin-notification; when it cannot deliver (no permission, no
 * plugin) the in-app toast notifier is used instead, so a notification is
 * never silently lost.
 */

export const NOTIFICATION_EVENTS: readonly NotificationEvent[] = [
  "failoverSwitch",
  "breakerOpen",
  "quotaNearLimit",
  "syncConflict",
  "updateAvailable",
  "switchFailed",
  "budgetAlert",
  "lowBalance",
];

export interface AppNotification {
  title: string;
  body?: string;
}

export interface Notifier {
  /** Delivers the notification; resolves false when it could not. */
  notify(notification: AppNotification): Promise<boolean>;
}

export function isNotificationEnabled(
  settings: NotificationSettings | undefined,
  event: NotificationEvent,
): boolean {
  return settings?.[event] !== false;
}

/** The same notification is not repeated within this window. */
export const DUPLICATE_WINDOW_MS = 60_000;

export interface NotifyOptions {
  /** Duplicate-suppression key (default: title and body). */
  key?: string;
  /** Use the in-app fallback when the desktop notifier fails (default). */
  fallback?: boolean;
}

export interface NotificationServiceOptions {
  notifier: Notifier;
  /** Used when `notifier` cannot deliver. */
  fallback: Notifier;
  getSettings: () => NotificationSettings | undefined;
  now?: () => number;
}

export class NotificationService {
  private readonly lastSent = new Map<string, number>();

  constructor(private readonly options: NotificationServiceOptions) {}

  /**
   * Notify about `event` unless it is switched off or the same `key` was
   * notified within the duplicate window. Resolves true when something
   * was shown. `fallback: false` skips the in-app fallback for events the
   * UI already reports in-app.
   */
  async notify(
    event: NotificationEvent,
    notification: AppNotification,
    options: NotifyOptions = {},
  ): Promise<boolean> {
    const key =
      options.key ?? `${notification.title}\n${notification.body ?? ""}`;
    if (!isNotificationEnabled(this.options.getSettings(), event)) {
      return false;
    }
    const now = (this.options.now ?? Date.now)();
    const dedupeKey = `${event}:${key}`;
    const last = this.lastSent.get(dedupeKey);
    if (last !== undefined && now - last < DUPLICATE_WINDOW_MS) {
      return false;
    }
    this.lastSent.set(dedupeKey, now);

    let delivered = false;
    try {
      delivered = await this.options.notifier.notify(notification);
    } catch {
      delivered = false;
    }
    if (delivered) return true;
    if (options.fallback === false) return false;
    return this.options.fallback.notify(notification);
  }
}
