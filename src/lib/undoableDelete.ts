import { useMemo, useSyncExternalStore } from "react";
import i18n from "i18next";
import { toast } from "sonner";
import { logger } from "@/lib/log";

/**
 * UX-05: soft delete with undo. The item disappears at once and an "Undo"
 * toast stays for `UNDO_WINDOW_MS`; only then is the real delete committed.
 * Lists hide pending items through `usePendingDeletes`, so a refetch during
 * the window cannot bring them back. A failed commit makes the item reappear
 * (the commit reports its own error).
 */
export const UNDO_WINDOW_MS = 10_000;

interface PendingDelete {
  timer: ReturnType<typeof setTimeout>;
  commit: () => Promise<unknown>;
  toastId: string | number;
}

const pending = new Map<string, PendingDelete>();
const listeners = new Set<() => void>();
let snapshot: ReadonlySet<string> = new Set();

function emit() {
  snapshot = new Set(pending.keys());
  for (const l of listeners) l();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Pending-delete scope of an app's provider list. */
export const providerDeleteScope = (appId: string) => `provider:${appId}`;
export const MCP_DELETE_SCOPE = "mcp";

const keyOf = (scope: string, id: string) => `${scope}\u0000${id}`;

/** Ids of `scope` whose deletion is pending (hide them from the list). */
export function usePendingDeletes(scope: string): ReadonlySet<string> {
  const all = useSyncExternalStore(
    subscribe,
    () => snapshot,
    () => snapshot,
  );
  return useMemo(() => {
    const prefix = `${scope}\u0000`;
    const ids = new Set<string>();
    for (const key of all) {
      if (key.startsWith(prefix)) ids.add(key.slice(prefix.length));
    }
    return ids;
  }, [all, scope]);
}

async function commitNow(key: string) {
  const entry = pending.get(key);
  if (!entry) return;
  clearTimeout(entry.timer);
  try {
    await entry.commit();
  } catch (error) {
    logger.error("[undoableDelete] commit failed", error);
  } finally {
    pending.delete(key);
    emit();
  }
}

export function scheduleUndoableDelete({
  scope,
  id,
  name,
  commit,
}: {
  scope: string;
  id: string;
  /** Shown in the toast. */
  name: string;
  /** The real delete; it should invalidate the list on success. */
  commit: () => Promise<unknown>;
}) {
  const key = keyOf(scope, id);
  if (pending.has(key)) return;
  const toastId = `undo-delete:${key}`;
  const timer = setTimeout(() => {
    void commitNow(key);
  }, UNDO_WINDOW_MS);
  pending.set(key, { timer, commit, toastId });
  emit();

  toast(i18n.t("common.deletedWithUndo", { name }), {
    id: toastId,
    duration: UNDO_WINDOW_MS,
    action: {
      label: i18n.t("common.undo"),
      onClick: () => undoDelete(scope, id),
    },
  });
}

/**
 * UX-07: soft-delete several items of one scope behind a single "Undo" toast;
 * undo brings all of them back. Each item commits on its own (a failed
 * commit makes only that item reappear).
 */
export function scheduleUndoableBulkDelete({
  scope,
  items,
}: {
  scope: string;
  items: ReadonlyArray<{ id: string; commit: () => Promise<unknown> }>;
}) {
  const fresh = items.filter((item) => !pending.has(keyOf(scope, item.id)));
  if (fresh.length === 0) return;
  const toastId = `undo-bulk-delete:${scope}:${fresh
    .map((item) => item.id)
    .join(",")}`;
  for (const item of fresh) {
    const key = keyOf(scope, item.id);
    const timer = setTimeout(() => {
      void commitNow(key);
    }, UNDO_WINDOW_MS);
    pending.set(key, { timer, commit: item.commit, toastId });
  }
  emit();

  toast(i18n.t("common.deletedManyWithUndo", { count: fresh.length }), {
    id: toastId,
    duration: UNDO_WINDOW_MS,
    action: {
      label: i18n.t("common.undo"),
      onClick: () => {
        for (const item of fresh) undoDelete(scope, item.id);
      },
    },
  });
}

/** Cancel a pending delete; the item reappears. Returns false if too late. */
export function undoDelete(scope: string, id: string): boolean {
  const key = keyOf(scope, id);
  const entry = pending.get(key);
  if (!entry) return false;
  clearTimeout(entry.timer);
  pending.delete(key);
  emit();
  toast.dismiss(entry.toastId);
  return true;
}

/** Commit every pending delete now (window closing, tests). */
export async function flushPendingDeletes() {
  await Promise.all([...pending.keys()].map((key) => commitNow(key)));
}

if (typeof window !== "undefined") {
  // best effort: don't silently drop deletes when the window goes away
  window.addEventListener("pagehide", () => {
    void flushPendingDeletes();
  });
}
