import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import type { AppId } from "@/lib/api/types";
import { getAppLabel } from "@/config/appConfig";
import { notifyError } from "@/lib/errors/notify";
import { runEach } from "@/lib/runEach";

/** An MCP server or skill as the bulk actions see it. */
export interface BulkListItem {
  id: string;
  name: string;
  apps: Partial<Record<AppId, boolean>>;
}

export type BulkListAction = "enable" | "disable" | "delete";

/**
 * Multi-select state for a list (UX-F4). Selected ids that disappear from
 * the list (deleted elsewhere, refetched) are dropped, so the toolbar never
 * counts items that are no longer shown.
 */
export function useBulkSelection(ids: string[]) {
  const [active, setActive] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const idKey = ids.join("\u0000");

  useEffect(() => {
    const present = new Set(idKey ? idKey.split("\u0000") : []);
    setSelected((prev) => {
      const next = new Set([...prev].filter((id) => present.has(id)));
      return next.size === prev.size ? prev : next;
    });
  }, [idKey]);

  const toggle = useCallback((id: string, checked: boolean) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (checked) next.add(id);
      else next.delete(id);
      return next;
    });
  }, []);

  const allSelected = ids.length > 0 && ids.every((id) => selected.has(id));

  const toggleAll = useCallback(() => {
    setSelected(allSelected ? new Set() : new Set(ids));
  }, [allSelected, ids]);

  const setMode = useCallback((on: boolean) => {
    setActive(on);
    if (!on) setSelected(new Set());
  }, []);

  return useMemo(
    () => ({
      active,
      setActive: setMode,
      selected,
      isSelected: (id: string) => selected.has(id),
      toggle,
      toggleAll,
      allSelected,
    }),
    [active, setMode, selected, toggle, toggleAll, allSelected],
  );
}

interface BulkListActionsOptions<T extends BulkListItem> {
  /** i18n namespace for the success messages: `mcp` or `skills`. */
  kind: "mcp" | "skills";
  setApp: (item: T, app: AppId, enabled: boolean) => Promise<unknown>;
  remove: (item: T) => Promise<unknown>;
  /** Re-creates a deleted item unchanged; offered as an 8 s Undo when set. */
  restore?: (item: T) => Promise<unknown>;
}

/**
 * Bulk enable / disable per app and delete for the MCP and skills lists
 * (UX-F4). Like the provider bulk actions, it only chains the existing
 * single-item commands and reports partial failures by name.
 */
export function useBulkListActions<T extends BulkListItem>({
  kind,
  setApp,
  remove,
  restore,
}: BulkListActionsOptions<T>) {
  const { t } = useTranslation();
  const [pending, setPending] = useState<BulkListAction | null>(null);

  const reportFailures = useCallback(
    (failed: T[], error: unknown) => {
      if (failed.length === 0) return;
      notifyError(
        t("bulkList.partialFailure", {
          count: failed.length,
          names: failed.map((item) => item.name).join(", "),
        }),
        error,
      );
    },
    [t],
  );

  const setAppForMany = useCallback(
    async (items: T[], app: AppId, enabled: boolean) => {
      setPending(enabled ? "enable" : "disable");
      try {
        // 已处于目标状态的项跳过，避免重复写入各应用的配置文件
        const changing = items.filter((item) => !!item.apps[app] !== enabled);
        if (changing.length === 0) {
          toast.info(
            t(
              enabled ? "bulkList.alreadyEnabled" : "bulkList.alreadyDisabled",
              { app: getAppLabel(app) },
            ),
            { closeButton: true },
          );
          return;
        }
        const { done, failed, error } = await runEach(changing, (item) =>
          setApp(item, app, enabled),
        );
        reportFailures(failed, error);
        if (done.length > 0) {
          toast.success(
            t(enabled ? "bulkList.enabledFor" : "bulkList.disabledFor", {
              count: done.length,
              app: getAppLabel(app),
            }),
            { closeButton: true },
          );
        }
      } finally {
        setPending(null);
      }
    },
    [reportFailures, setApp, t],
  );

  const deleteMany = useCallback(
    async (items: T[]) => {
      setPending("delete");
      try {
        const { done, failed, error } = await runEach(items, remove);
        reportFailures(failed, error);
        if (done.length === 0) return;
        toast.success(t(`bulkList.${kind}.deleted`, { count: done.length }), {
          closeButton: true,
          duration: restore ? 8000 : undefined,
          action: restore
            ? {
                label: t("common.undo"),
                onClick: () => {
                  void (async () => {
                    const undo = await runEach(done, restore);
                    if (undo.failed.length > 0) {
                      notifyError(t("notifications.undoFailed"), undo.error);
                    }
                  })();
                },
              }
            : undefined,
        });
      } finally {
        setPending(null);
      }
    },
    [kind, remove, reportFailures, restore, t],
  );

  return { pending, setAppForMany, deleteMany };
}
