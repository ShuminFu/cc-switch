import type { RefObject } from "react";

type Action<T> = (handle: T) => void;

/** Calls made before the panel mounts are kept this long. */
export const QUEUED_ACTION_TTL_MS = 10_000;

/**
 * A ref for the imperative handle of a lazily loaded panel.
 *
 * Header buttons call `ref.current?.openAdd()`. While the panel's chunk is
 * still loading the real handle does not exist yet, so a plain ref silently
 * dropped the click. `current` here is always a stand-in handle: calls are
 * forwarded once the panel has mounted, or queued and replayed when it
 * mounts (if that happens within `QUEUED_ACTION_TTL_MS`, so a stale click
 * never fires later out of context).
 *
 * React writes the mounted handle (and `null` on unmount) to `current`.
 */
export function createQueuedHandleRef<T extends object>(
  methods: readonly (keyof T & string)[],
  now: () => number = Date.now,
): RefObject<T> {
  let mounted: T | null = null;
  let queue: { at: number; run: Action<T> }[] = [];

  const flush = () => {
    const handle = mounted;
    if (!handle) return;
    const cutoff = now() - QUEUED_ACTION_TTL_MS;
    const pending = queue.filter((entry) => entry.at >= cutoff);
    queue = [];
    pending.forEach((entry) => entry.run(handle));
  };

  const standIn = Object.fromEntries(
    methods.map((method) => [
      method,
      (...args: unknown[]) => {
        const run: Action<T> = (handle) =>
          (handle[method] as (...a: unknown[]) => unknown)(...args);
        if (mounted) {
          run(mounted);
        } else {
          queue.push({ at: now(), run });
        }
      },
    ]),
  ) as T;

  return {
    get current() {
      return standIn;
    },
    set current(handle: T | null) {
      mounted = handle;
      // Replay after the commit that attached the handle.
      if (handle && queue.length > 0) queueMicrotask(flush);
    },
  } as RefObject<T>;
}
