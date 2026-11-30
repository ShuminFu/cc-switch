import {
  listen,
  type EventCallback,
  type UnlistenFn,
} from "@tauri-apps/api/event";

/**
 * `listen()` that never produces an unhandled rejection (CCS-530).
 * `listen` returns a promise, so wrapping `void listen(...)` in try/catch
 * catches nothing; a failed subscription (e.g. outside Tauri) is logged here
 * and resolves to `undefined`.
 */
export function safeListen<T>(
  event: string,
  handler: EventCallback<T>,
): Promise<UnlistenFn | undefined> {
  return listen<T>(event, handler).catch((error: unknown) => {
    console.error(`Failed to subscribe to ${event}`, error);
    return undefined;
  });
}
