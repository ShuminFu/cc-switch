import { useCallback, useMemo, useState } from "react";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { getVersion } from "@tauri-apps/api/app";
import { settingsApi } from "@/lib/api";
import type { ToolVersion } from "@/lib/api/bindings/misc";
import { queryKeys } from "@/lib/query/keys";

export interface WslShellPreference {
  wslShell?: string | null;
  wslShellFlag?: string | null;
}

/**
 * 工具版本探测代价高：每个工具一次 `--version` 子进程 + 一次 npm / GitHub / PyPI
 * 网络请求。结果按工具缓存 10 分钟，并在整个会话内保留（设置页切走再切回不会重查）；
 * 窗口聚焦不触发重查。手动刷新与单工具刷新会立即重查。
 */
export const TOOL_VERSIONS_STALE_MS = 10 * 60 * 1000;

async function probe(
  tools: string[],
  overrides?: Record<string, WslShellPreference>,
): Promise<ToolVersion[]> {
  return settingsApi.getToolVersions(tools, overrides);
}

/**
 * 本机 CLI 工具版本（REF-03：取代 AboutSection 里手写的模块级缓存）。
 *
 * - 每个工具一个查询，各自完成即各自显示（渐进式加载）；
 * - `refreshToolVersions(names, overrides)` 立即重查并返回新结果（升级后据此判断版本是否变化）；
 * - `loadAllToolVersions({ force: true })` 逐工具并发重查全部。
 */
export function useToolVersions(
  toolNames: readonly string[],
  wslShellByTool: Record<string, WslShellPreference>,
) {
  const queryClient = useQueryClient();
  const [refreshing, setRefreshing] = useState<Record<string, boolean>>({});
  const [forcingAll, setForcingAll] = useState(false);

  // combine 的返回值做了结构共享：数据未变时引用稳定，可直接作依赖
  const { toolVersions, fetching, awaitingFirst } = useQueries({
    queries: toolNames.map((name) => ({
      queryKey: queryKeys.toolVersion(name),
      queryFn: async () => {
        const pref = wslShellByTool[name];
        const [version] = await probe(
          [name],
          pref ? { [name]: pref } : undefined,
        );
        return version ?? null;
      },
      staleTime: TOOL_VERSIONS_STALE_MS,
      gcTime: Infinity,
      retry: false,
      refetchOnWindowFocus: false,
    })),
    combine: (results) => ({
      toolVersions: results
        .map((r) => r.data)
        .filter((v): v is ToolVersion => Boolean(v)),
      fetching: results.map((r) => r.isFetching),
      awaitingFirst: results.some((r) => r.isFetching && r.data === undefined),
    }),
  });

  const loadingTools = useMemo(() => {
    const out: Record<string, boolean> = {};
    toolNames.forEach((name, i) => {
      out[name] = Boolean(refreshing[name]) || fetching[i] === true;
    });
    return out;
  }, [toolNames, refreshing, fetching]);

  const isLoadingTools = forcingAll || awaitingFirst;

  const refreshToolVersions = useCallback(
    async (
      names: string[],
      overrides?: Record<string, WslShellPreference>,
    ): Promise<ToolVersion[]> => {
      if (names.length === 0) return [];
      const mark = (value: boolean) =>
        setRefreshing((prev) => {
          const next = { ...prev };
          for (const n of names) next[n] = value;
          return next;
        });
      mark(true);
      try {
        const updated = await probe(names, overrides);
        for (const tool of updated) {
          queryClient.setQueryData(queryKeys.toolVersion(tool.name), tool);
        }
        return updated;
      } catch (error) {
        console.error("[useToolVersions] Failed to refresh tools", error);
        return [];
      } finally {
        mark(false);
      }
    },
    [queryClient],
  );

  const loadAllToolVersions = useCallback(
    async (options?: { force?: boolean }) => {
      if (!options?.force) return; // 挂载时由查询自身按 staleTime 决定是否重查
      setForcingAll(true);
      try {
        await Promise.all(
          toolNames.map((name) => refreshToolVersions([name], wslShellByTool)),
        );
      } finally {
        setForcingAll(false);
      }
    },
    [toolNames, wslShellByTool, refreshToolVersions],
  );

  return {
    toolVersions,
    isLoadingTools,
    loadingTools,
    refreshToolVersions,
    loadAllToolVersions,
  };
}

/** 本应用版本（本地调用、无网络）；缓存到会话结束 */
export function useAppVersion() {
  const query = useQuery({
    queryKey: queryKeys.appVersion,
    queryFn: async () => {
      try {
        return await getVersion();
      } catch (error) {
        console.error("[useAppVersion] Failed to load app version", error);
        return null;
      }
    },
    staleTime: Infinity,
    gcTime: Infinity,
  });
  return { version: query.data ?? null, isLoadingVersion: query.isPending };
}
