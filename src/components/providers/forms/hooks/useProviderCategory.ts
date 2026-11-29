import { useState, useEffect } from "react";
import type { ProviderCategory } from "@/types";

interface UseProviderCategoryProps<P> {
  selectedPresetId: string | null;
  isEditMode: boolean;
  initialCategory?: ProviderCategory;
  /** Presets offered by the form, keyed by their stable id. */
  presetEntries: ReadonlyArray<{ id: string; preset: P }>;
  /** Category a preset puts the form into. */
  resolveCategory: (preset: P) => ProviderCategory | undefined;
}

/**
 * 管理供应商类别状态
 * 根据选择的预设自动更新类别
 *
 * Presets are looked up by their stable id in `presetEntries` (FE-01/FE-02),
 * so bundled and remote-catalog presets both resolve.
 */
export function useProviderCategory<P>({
  selectedPresetId,
  isEditMode,
  initialCategory,
  presetEntries,
  resolveCategory,
}: UseProviderCategoryProps<P>) {
  const [category, setCategory] = useState<ProviderCategory | undefined>(
    // 编辑模式：使用 initialCategory
    isEditMode ? initialCategory : undefined,
  );

  useEffect(() => {
    // 编辑模式：只在初始化时设置，后续不自动更新
    if (isEditMode) {
      setCategory(initialCategory);
      return;
    }

    if (selectedPresetId === "custom") {
      setCategory("custom");
      return;
    }

    if (!selectedPresetId) return;

    const entry = presetEntries.find((item) => item.id === selectedPresetId);
    if (entry) {
      setCategory(resolveCategory(entry.preset));
    }
  }, [
    selectedPresetId,
    isEditMode,
    initialCategory,
    presetEntries,
    resolveCategory,
  ]);

  return { category, setCategory };
}
