import { useCallback, useEffect, useRef, useState } from "react";
import type { CodexCatalogModel } from "@/types";

export type CodexCatalogRow = CodexCatalogModel & { rowId: string };

export function createCatalogRow(
  seed?: Partial<CodexCatalogModel>,
): CodexCatalogRow {
  return {
    rowId: crypto.randomUUID(),
    model: seed?.model ?? "",
    displayName: seed?.displayName ?? "",
    contextWindow: seed?.contextWindow ?? "",
    // Carry native-profile overrides verbatim (not user-editable in the row UI,
    // but must survive load->save so the official catalog fidelity is kept).
    ...(seed?.supportsParallelToolCalls !== undefined
      ? { supportsParallelToolCalls: seed.supportsParallelToolCalls }
      : {}),
    ...(seed?.inputModalities ? { inputModalities: seed.inputModalities } : {}),
    ...(seed?.baseInstructions
      ? { baseInstructions: seed.baseInstructions }
      : {}),
  };
}

// Compares rows (with rowId) to incoming models (without) by data fields only,
// so both sync effects can use the same equality definition. Hidden native-profile
// fields are included so switching between providers with identical visible fields
// but different base_instructions / tools / modalities still rebuilds the rows.
export function catalogRowsMatchModels(
  rows: CodexCatalogModel[],
  models: CodexCatalogModel[],
): boolean {
  if (rows.length !== models.length) return false;
  return rows.every((row, i) => {
    const incoming = models[i];
    return (
      row.model === (incoming.model ?? "") &&
      (row.displayName ?? "") === (incoming.displayName ?? "") &&
      String(row.contextWindow ?? "") ===
        String(incoming.contextWindow ?? "") &&
      (row.supportsParallelToolCalls ?? null) ===
        (incoming.supportsParallelToolCalls ?? null) &&
      (row.baseInstructions ?? "") === (incoming.baseInstructions ?? "") &&
      JSON.stringify(row.inputModalities ?? []) ===
        JSON.stringify(incoming.inputModalities ?? [])
    );
  });
}

/**
 * Editable rows of the Codex model catalog (CCS-1211). Rows carry a view
 * `rowId` so focus survives edits; the parent only ever sees the models.
 */
export function useCodexCatalogRows(
  catalogModels: CodexCatalogModel[],
  onCatalogModelsChange?: (models: CodexCatalogModel[]) => void,
) {
  const [rows, setRows] = useState<CodexCatalogRow[]>(() =>
    catalogModels.map((m) => createCatalogRow(m)),
  );
  // What was last sent to the parent, so its echo is not sent back.
  const lastSentRef = useRef<CodexCatalogModel[]>(catalogModels);

  // Parent → rows: rebuild row ids only when the data really changed
  // (preset switch, edit load); otherwise keep them so focus is not lost.
  useEffect(() => {
    setRows((current) =>
      catalogRowsMatchModels(current, catalogModels)
        ? current
        : catalogModels.map((m) => createCatalogRow(m)),
    );
    lastSentRef.current = catalogModels;
  }, [catalogModels]);

  // Rows → parent, without the view-only row ids. catalogModels is not a
  // dependency: a parent update must not echo back.
  useEffect(() => {
    if (!onCatalogModelsChange) return;
    if (catalogRowsMatchModels(rows, lastSentRef.current)) return;
    const next: CodexCatalogModel[] = rows.map(
      ({ rowId: _rowId, ...rest }) => rest,
    );
    lastSentRef.current = next;
    onCatalogModelsChange(next);
  }, [rows, onCatalogModelsChange]);

  const addRow = useCallback(
    (seed?: Partial<CodexCatalogModel>) => {
      if (!onCatalogModelsChange) return;
      setRows((current) => [...current, createCatalogRow(seed)]);
    },
    [onCatalogModelsChange],
  );

  const updateRow = useCallback(
    (index: number, patch: Partial<CodexCatalogModel>) => {
      setRows((current) =>
        current.map((row, i) => (i === index ? { ...row, ...patch } : row)),
      );
    },
    [],
  );

  const removeRow = useCallback((index: number) => {
    setRows((current) => current.filter((_, i) => i !== index));
  }, []);

  return { rows, addRow, updateRow, removeRow };
}
