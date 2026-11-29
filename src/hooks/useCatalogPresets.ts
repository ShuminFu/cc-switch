import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";

import { catalogApi } from "@/lib/api/catalog";
import { presetSlug } from "@/config/presetIds";

export interface CatalogPresetEntry<T> {
  id: string;
  preset: T;
}

/**
 * Presets from the signed remote catalog for `appId` that are not already
 * bundled (matched by name). Ids are prefixed with `catalog-` so they never
 * collide with bundled preset ids (FEAT-08).
 */
export function useCatalogPresets<T extends { name: string }>(
  appId: string,
  bundledNames: readonly string[],
): CatalogPresetEntry<T>[] {
  const { data } = useQuery({
    queryKey: ["catalog"],
    queryFn: catalogApi.get,
    staleTime: 60 * 60 * 1000,
    retry: false,
  });
  return useMemo(() => {
    const list = (data?.presets?.[appId] ?? []) as T[];
    const known = new Set(bundledNames.map((n) => n.toLowerCase()));
    return list
      .filter(
        (p) => typeof p?.name === "string" && !known.has(p.name.toLowerCase()),
      )
      .map((preset) => ({ id: `catalog-${presetSlug(preset.name)}`, preset }));
  }, [data, appId, bundledNames]);
}
