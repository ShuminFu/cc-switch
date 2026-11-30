/**
 * Presets from installed signed packs (CCS-735). Built-in presets are
 * TypeScript modules in this folder; pack presets come from the backend
 * (verified on every read) and are appended to the preset selector.
 */
import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { packsApi, type PackPreset } from "@/lib/api/packs";
import { queryKeys } from "@/lib/query/keys";
import type { PresetEntry } from "@/components/providers/forms/sections/types";

/** Stable selector id of a pack preset. */
export function packPresetId(preset: PackPreset): string {
  return `pack:${preset.packId}:${preset.app}:${preset.index}`;
}

/** Pack presets of `appId` as preset-selector entries. */
export function toPackPresetEntries(
  presets: PackPreset[],
  appId: string,
): PresetEntry[] {
  return presets
    .filter((p) => p.app === appId)
    .map((p) => ({
      id: packPresetId(p),
      preset: {
        ...p.preset,
        isPartner: false,
      } as unknown as PresetEntry["preset"],
    }));
}

export function usePackPresetEntries(appId: string): PresetEntry[] {
  const { data } = useQuery({
    queryKey: queryKeys.packs.presets,
    queryFn: () => packsApi.presets(),
    staleTime: 60_000,
  });
  return useMemo(() => toPackPresetEntries(data ?? [], appId), [data, appId]);
}
