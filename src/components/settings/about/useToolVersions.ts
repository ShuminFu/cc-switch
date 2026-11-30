import { useCallback, useMemo, useRef, useState } from "react";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { getVersion } from "@tauri-apps/api/app";
import { settingsApi } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import { isUpdateAvailable } from "@/lib/version";
import {
  TOOL_NAMES,
  type ToolName,
  type ToolVersion,
  type WslShellPreference,
} from "./toolMeta";

/**
 * Probing a tool is expensive (a `--version` subprocess plus a registry
 * request), and the settings tabs unmount inactive panels. Versions live in
 * the query cache for the whole session and are re-probed only once stale
 * or on an explicit refresh.
 */
export const TOOL_VERSION_STALE_MS = 10 * 60 * 1000;

type WslPrefs = Record<string, WslShellPreference>;

/** App version (local call, no network) cached for the session. */
export function useAppVersion() {
  const query = useQuery({
    queryKey: queryKeys.appVersion,
    queryFn: () => getVersion(),
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
  });
  return {
    version: query.data ?? null,
    isLoading: query.isPending,
  };
}

/**
 * One query per tool (`queryKeys.toolVersion(name)`), probed concurrently so
 * each card updates as soon as its own probe returns.
 */
export function useToolVersions(wslShellByTool: WslPrefs) {
  const queryClient = useQueryClient();
  // Probes always use the shell preferences current at fetch time.
  const prefsRef = useRef(wslShellByTool);
  prefsRef.current = wslShellByTool;
  // Tools refreshed on their own (shell change, after an install) do not
  // put the whole section into its loading state.
  const [singleRefreshes, setSingleRefreshes] = useState<Set<string>>(
    () => new Set(),
  );

  const probe = useCallback(
    async (name: ToolName, prefs: WslPrefs): Promise<ToolVersion | null> => {
      const result = await settingsApi.getToolVersions([name], prefs);
      const found = result.find((tool) => tool.name === name);
      if (found) return found;
      // Nothing reported for this tool: keep what we had.
      return (
        queryClient.getQueryData<ToolVersion | null>(
          queryKeys.toolVersion(name),
        ) ?? null
      );
    },
    [queryClient],
  );

  const results = useQueries({
    queries: TOOL_NAMES.map((name) => ({
      queryKey: queryKeys.toolVersion(name),
      queryFn: () => probe(name, prefsRef.current),
      staleTime: TOOL_VERSION_STALE_MS,
      gcTime: Infinity,
      retry: false,
      refetchOnWindowFocus: false,
    })),
  });

  const toolVersionByName = useMemo(() => {
    const map = new Map<string, ToolVersion>();
    results.forEach((result) => {
      if (result.data) map.set(result.data.name, result.data);
    });
    return map;
  }, [results]);

  const fetchingByName = new Map<ToolName, boolean>(
    TOOL_NAMES.map((name, index) => [name, results[index].isFetching]),
  );
  const isLoadingTools = TOOL_NAMES.some(
    (name) => fetchingByName.get(name) && !singleRefreshes.has(name),
  );

  /** Re-probe one tool now; resolves to the fresh result (or null on error). */
  const refreshTool = useCallback(
    async (
      name: ToolName,
      overrides?: WslPrefs,
    ): Promise<ToolVersion | null> => {
      setSingleRefreshes((prev) => new Set(prev).add(name));
      try {
        return await queryClient.fetchQuery({
          queryKey: queryKeys.toolVersion(name),
          queryFn: () => probe(name, overrides ?? prefsRef.current),
          staleTime: 0,
        });
      } catch {
        return null;
      } finally {
        setSingleRefreshes((prev) => {
          const next = new Set(prev);
          next.delete(name);
          return next;
        });
      }
    },
    [probe, queryClient],
  );

  /** Re-probe every tool, ignoring freshness. */
  const refreshAll = useCallback(async () => {
    await Promise.all(
      TOOL_NAMES.map((name) =>
        queryClient.refetchQueries({
          queryKey: queryKeys.toolVersion(name),
          exact: true,
        }),
      ),
    );
  }, [queryClient]);

  const updatableToolNames = TOOL_NAMES.filter((name) => {
    const tool = toolVersionByName.get(name);
    return isUpdateAvailable(tool?.version, tool?.latest_version);
  });

  return {
    toolVersionByName,
    isToolFetching: (name: ToolName) => Boolean(fetchingByName.get(name)),
    isLoadingTools,
    updatableToolNames,
    refreshTool,
    refreshAll,
  };
}
