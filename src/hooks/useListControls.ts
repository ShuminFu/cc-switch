import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { filterBySearch } from "@/lib/listSearch";
import { useListSelection } from "@/hooks/useListSelection";

/**
 * UX-07: search query, filtered items and selection for one list, plus a
 * runner for bulk actions that reports one summary toast.
 */
export function useListControls<T>(
  items: readonly T[],
  getId: (item: T) => string,
  fields: (item: T) => ReadonlyArray<string | null | undefined>,
) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [isBulkBusy, setIsBulkBusy] = useState(false);

  // `getId` / `fields` are expected to be stable (module-level) functions.
  const visible = useMemo(
    () => filterBySearch(items, query, fields),
    [items, query, fields],
  );
  const visibleIds = useMemo(() => visible.map(getId), [visible, getId]);
  const selection = useListSelection(visibleIds);

  /** Applies `action` to each id in turn; failures don't stop the rest. */
  const runBulk = useCallback(
    async (
      ids: readonly string[],
      action: (id: string) => Promise<unknown>,
    ) => {
      setIsBulkBusy(true);
      let failed = 0;
      for (const id of ids) {
        try {
          await action(id);
        } catch {
          failed++;
        }
      }
      setIsBulkBusy(false);
      if (failed > 0) {
        toast.error(t("list.bulkFailed", { failed, total: ids.length }));
      } else {
        toast.success(t("list.bulkDone", { count: ids.length }), {
          closeButton: true,
        });
      }
      return { failed };
    },
    [t],
  );

  return { query, setQuery, visible, selection, runBulk, isBulkBusy };
}
