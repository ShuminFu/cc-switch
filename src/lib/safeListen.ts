import {
  listen,
  type EventCallback,
  type UnlistenFn,
} from "@tauri-apps/api/event";
import type { Events as GeneratedEvents } from "@/types/generated/ipc";
import type { Refine } from "@/types/refine";
import type { BudgetAlert } from "@/types/routing";

/**
 * Tauri events the backend emits and their payloads, generated from the
 * Rust payload types (src-tauri/src/ipc_types.rs, CCS-1206), with payloads
 * narrowed like the command results. tests/lib/tauriEvents.test.mjs checks
 * the names against the Rust `emit` sites.
 */
export type Events = Refine<GeneratedEvents, { "budget-alert": BudgetAlert }>;
export type EventName = keyof Events;
export type EventPayload<E extends EventName> = Events[E];

/**
 * Typed `listen()` that never produces an unhandled rejection (CCS-530,
 * CCS-1206). `listen` returns a promise, so wrapping `void listen(...)` in
 * try/catch catches nothing; a failed subscription (e.g. outside Tauri) is
 * logged here and resolves to `undefined`.
 */
export function typedListen<E extends EventName>(
  event: E,
  handler: EventCallback<Events[E]>,
): Promise<UnlistenFn | undefined> {
  return listen<Events[E]>(event, handler).catch((error: unknown) => {
    console.error(`Failed to subscribe to ${event}`, error);
    return undefined;
  });
}
