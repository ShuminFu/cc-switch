import { useCallback } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { settingsApi } from "@/lib/api/settings";
import { queryKeys } from "@/lib/query/keys";
import type { Settings } from "@/types";

/** Boolean "already acknowledged" flags stored in settings. */
export type AcknowledgeFlag = {
  [K in keyof Settings]-?: K extends `${string}Confirmed`
    ? NonNullable<Settings[K]> extends boolean
      ? K
      : never
    : never;
}[keyof Settings];

/**
 * Persist an acknowledge flag as a key-level patch (CCS-528). Unlike
 * `settingsApi.save({ ...cachedSettings, flag: true })` this never writes the
 * rest of a possibly stale settings snapshot back, so changes made meanwhile
 * by another view, the tray or the backend survive.
 */
export function useAcknowledgeFlag(flag: AcknowledgeFlag) {
  const queryClient = useQueryClient();
  return useCallback(async () => {
    await settingsApi.patch({ [flag]: true } as Partial<Settings>);
    await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
  }, [flag, queryClient]);
}
