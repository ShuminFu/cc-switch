import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";

import { appsApi, type AppInfo } from "@/lib/api/apps";
import type { AppId } from "@/lib/api/types";
import { APP_ICON_MAP, MCP_APP_IDS } from "@/config/appConfig";

/** The backend app registry (REF-01); static for the app's lifetime. */
export function useAppCapabilities() {
  return useQuery<AppInfo[]>({
    queryKey: ["appCapabilities"],
    queryFn: appsApi.getAppCapabilities,
    staleTime: Infinity,
  });
}

/**
 * Apps shown in the MCP enablement matrix, derived from the backend
 * capabilities (FEAT-11). Falls back to the static list while loading.
 */
export function useMcpAppIds(): AppId[] {
  const { data } = useAppCapabilities();
  return useMemo(() => {
    if (!data?.length) return MCP_APP_IDS;
    const ids = data
      .filter((app) => app.capabilities.mcp)
      .map((app) => app.id as AppId)
      .filter((id) => id in APP_ICON_MAP);
    return ids.length ? ids : MCP_APP_IDS;
  }, [data]);
}
