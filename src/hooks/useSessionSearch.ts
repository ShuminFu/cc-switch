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

type SessionIndex = InstanceType<typeof FlexSearch.Index>;

const byRecency = (a: SessionMeta, b: SessionMeta) => {
  const aTs = a.lastActiveAt ?? a.createdAt ?? 0;
  const bTs = b.lastActiveAt ?? b.createdAt ?? 0;
  return bTs - aTs;
};

/** 为全部会话建立索引，索引 id 即会话在 `sessions` 中的下标。 */
const buildSessionIndex = (sessions: SessionMeta[]): SessionIndex => {
  const index = new FlexSearch.Index({
    tokenize: "full",
    resolution: 9,
  });

  sessions.forEach((session, idx) => {
    const metaContent = [
      session.sessionId,
      session.title,
      session.summary,
      session.projectDir,
      session.sourcePath,
    ]
      .filter(Boolean)
      .join(" ");

    index.add(idx, metaContent);
  });

  return index;
};

/**
 * 使用 FlexSearch 实现会话全文搜索
 * 索引会话元数据（标题、摘要、项目目录等）
 *
 * 索引覆盖全部会话，只在第一次非空查询时构建，并按 `sessions` 缓存：
 * 打开页面或切换供应商筛选都不会构建索引，供应商筛选作用在命中结果上。
 */
export function useSessionSearch({
  sessions,
  providerFilter,
}: UseSessionSearchOptions): UseSessionSearchResult {
  const getIndex = useMemo(() => {
    let index: SessionIndex | null = null;
    return () => (index ??= buildSessionIndex(sessions));
  }, [sessions]);

  const providerSessionsByRecency = useMemo(() => {
    const providerSessions =
      providerFilter === "all"
        ? sessions
        : sessions.filter((s) => s.providerId === providerFilter);
    return [...providerSessions].sort(byRecency);
  }, [sessions, providerFilter]);

  const search = useCallback(
    (query: string): SessionMeta[] => {
      const needle = query.trim();

      if (!needle) {
        return providerSessionsByRecency;
      }

      if (sessions.length === 0) {
        return [];
      }

      // FlexSearch 的同分结果按插入顺序返回，因此先全量检索再按供应商过滤，
      // 与只为该供应商建立索引时的结果顺序一致。
      const hits = (
        getIndex().search(needle, { limit: sessions.length }) as number[]
      ).map((idx) => sessions[idx]);

      return providerFilter === "all"
        ? hits
        : hits.filter((s) => s.providerId === providerFilter);
    },
    [getIndex, sessions, providerFilter, providerSessionsByRecency],
  );

  return { search };
}
