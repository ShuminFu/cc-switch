import { useCallback, useMemo } from "react";
import FlexSearch from "flexsearch";
import type { SessionMeta } from "@/types";

interface UseSessionSearchOptions {
  sessions: SessionMeta[];
  providerFilter: string;
}

interface UseSessionSearchResult {
  search: (query: string) => SessionMeta[];
}

const recency = (s: SessionMeta) => s.lastActiveAt ?? s.createdAt ?? 0;
const byRecency = (a: SessionMeta, b: SessionMeta) => recency(b) - recency(a);

const searchableText = (session: SessionMeta) =>
  [session.sessionId, session.title, session.summary, session.projectDir]
    .filter(Boolean)
    .join(" ");

/**
 * 会话元数据全文搜索（PERF-03）。
 *
 * - 索引只随会话列表重建，切换供应商筛选不再重建（搜索后再按供应商过滤）；
 * - `forward` 分词：前缀匹配，内存与构建成本远低于 `full`；
 * - 不索引 `sourcePath`（长路径会撑大索引且几乎不会被搜索）；
 * - 前缀索引无结果时回退到大小写不敏感的子串匹配，保留"搜中间片段"的能力；
 * - 有无查询都按最近活跃时间排序。
 */
export function useSessionSearch({
  sessions,
  providerFilter,
}: UseSessionSearchOptions): UseSessionSearchResult {
  const index = useMemo(() => {
    const nextIndex = new FlexSearch.Index({ tokenize: "forward" });
    sessions.forEach((session, idx) => {
      nextIndex.add(idx, searchableText(session));
    });
    return nextIndex;
  }, [sessions]);

  const matchesProvider = useCallback(
    (s: SessionMeta) =>
      providerFilter === "all" || s.providerId === providerFilter,
    [providerFilter],
  );

  const search = useCallback(
    (query: string): SessionMeta[] => {
      const needle = query.trim();

      if (!needle) {
        return sessions.filter(matchesProvider).sort(byRecency);
      }

      let hits = (
        index.search(needle, { limit: sessions.length }) as number[]
      ).map((idx) => sessions[idx]);

      if (hits.length === 0) {
        const lower = needle.toLowerCase();
        hits = sessions.filter((s) =>
          searchableText(s).toLowerCase().includes(lower),
        );
      }

      return hits.filter(matchesProvider).sort(byRecency);
    },
    [index, sessions, matchesProvider],
  );

  return { search };
}
