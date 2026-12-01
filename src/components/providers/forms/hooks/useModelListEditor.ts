import { useCallback, useRef, useState } from "react";

let keySeq = 0;
const newRowKey = () =>
  typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
    ? crypto.randomUUID()
    : `model-row-${++keySeq}`;

/**
 * Add / remove / edit rows of an array-shaped model list with stable row
 * ids (REF-25).
 *
 * Expanded ("advanced") state is keyed by the row id rather than the index,
 * so removing row 1 doesn't hand its expanded state to the row that slides
 * into its place.
 */
export function useModelListEditor<T extends object>(
  models: T[],
  onModelsChange: (models: T[]) => void,
  createEmpty: () => T,
) {
  // A ref rather than state: adding/removing rows must not re-key unrelated
  // inputs (would drop focus mid-typing).
  const keysRef = useRef<string[]>([]);
  while (keysRef.current.length < models.length) {
    keysRef.current.push(newRowKey());
  }
  if (keysRef.current.length > models.length) {
    keysRef.current.length = models.length;
  }
  const keys = keysRef.current;

  const [expanded, setExpanded] = useState<ReadonlySet<string>>(
    () => new Set(),
  );

  const isExpanded = (index: number) => {
    const key = keys[index];
    return key !== undefined && expanded.has(key);
  };

  const toggleExpanded = useCallback((index: number) => {
    const key = keysRef.current[index];
    if (key === undefined) return;
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }, []);

  const add = () => {
    keysRef.current.push(newRowKey());
    onModelsChange([...models, createEmpty()]);
  };

  const remove = (index: number) => {
    const [removed] = keysRef.current.splice(index, 1);
    const next = [...models];
    next.splice(index, 1);
    onModelsChange(next);
    if (removed !== undefined) {
      setExpanded((prev) => {
        if (!prev.has(removed)) return prev;
        const updated = new Set(prev);
        updated.delete(removed);
        return updated;
      });
    }
  };

  const update = (index: number, patch: Partial<T>) => {
    const next = [...models];
    next[index] = { ...next[index], ...patch };
    onModelsChange(next);
  };

  return { keys, isExpanded, toggleExpanded, add, remove, update };
}
