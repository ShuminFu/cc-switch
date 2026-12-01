import { useCallback, useMemo, useState } from "react";

/**
 * UX-07: multi-select state for a list. Selection is kept to ids that are
 * still in `ids` (items that disappear or are filtered out drop out of the
 * selection), so bulk actions never touch hidden rows.
 */
export function useListSelection(ids: readonly string[]) {
  const [selected, setSelected] = useState<ReadonlySet<string>>(
    () => new Set(),
  );

  const visible = useMemo(() => new Set(ids), [ids]);
  const effective = useMemo(
    () => [...selected].filter((id) => visible.has(id)),
    [selected, visible],
  );

  const isSelected = useCallback(
    (id: string) => selected.has(id) && visible.has(id),
    [selected, visible],
  );

  const toggle = useCallback((id: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  const allSelected = ids.length > 0 && effective.length === ids.length;

  const toggleAll = useCallback(() => {
    setSelected(allSelected ? new Set() : new Set(ids));
  }, [allSelected, ids]);

  const clear = useCallback(() => setSelected(new Set()), []);

  return {
    selectedIds: effective,
    count: effective.length,
    allSelected,
    someSelected: effective.length > 0 && !allSelected,
    isSelected,
    toggle,
    toggleAll,
    clear,
  };
}

export type ListSelection = ReturnType<typeof useListSelection>;
