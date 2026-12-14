import { useState, useEffect } from "react";
import type { ProviderCategory } from "@/types";
import type { PresetEntry } from "../ProviderPresetSelector";

interface UseProviderCategoryProps {
  selectedPresetId: string | null;
  /** The entries the preset picker shows; ids are resolved against these. */
  presetEntries: PresetEntry[];
  isEditMode: boolean;
  initialCategory?: ProviderCategory;
}

/** Category a preset implies (official presets may only set isOfficial). */
export const presetCategory = (
  preset: PresetEntry["preset"],
): ProviderCategory | undefined =>
  preset.category ||
  ("isOfficial" in preset && preset.isOfficial ? "official" : undefined);

/**
 * 管理供应商类别状态
 * 根据选择的预设自动更新类别
 */
export function useProviderCategory({
  selectedPresetId,
  presetEntries,
  isEditMode,
  initialCategory,
}: UseProviderCategoryProps) {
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

    // Resolve through the same entries the picker built the id from, so a
    // hidden or reordered preset can never shift the category to a neighbour.
    const entry = presetEntries.find((item) => item.id === selectedPresetId);
    if (entry) {
      setCategory(presetCategory(entry.preset));
    }
  }, [selectedPresetId, presetEntries, isEditMode, initialCategory]);

  return { category, setCategory };
}
