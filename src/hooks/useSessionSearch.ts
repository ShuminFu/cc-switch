import { useCallback, useMemo } from "react";
import FlexSearch from "flexsearch";
import { useQuery } from "@tanstack/react-query";
import type { SessionMeta } from "@/types";
import { sessionsApi, type SessionSearchHit } from "@/lib/api/sessions";
import { queryKeys } from "@/lib/query/keys";
import { useDebouncedValue } from "@/hooks/useDebouncedValue";

const contentKey = (providerId: string, sourcePath: string | undefined) =>
  `${providerId}\u0000${sourcePath ?? ""}`;

/**
 * UX-07: message-content matches from the backend, debounced. Queries under
 * two characters are not sent (too broad to be useful).
 */
export function useSessionContentSearch(query: string) {
  const debounced = useDebouncedValue(query.trim(), 300);
  const enabled = debounced.length >= 2;
  const result = useQuery({
    queryKey: queryKeys.sessionContentSearch(debounced),
    queryFn: () => sessionsApi.searchContents(debounced),
    enabled,
    staleTime: 30_000,
  });
  const hits = useMemo(() => {
    const map = new Map<string, SessionSearchHit>();
    if (enabled) {
      for (const hit of result.data ?? []) {
        map.set(contentKey(hit.providerId, hit.sourcePath), hit);
      }
    }
    return map;
  }, [enabled, result.data]);
  return { hits, isSearching: enabled && result.isFetching };
}

interface UseSessionSearchOptions {
  sessions: SessionMeta[];
  providerFilter: string;
  /** UX-07: sessions whose message content matched (from the backend). */
  contentHits?: Map<string, SessionSearchHit>;
}

interface UseSessionSearchResult {
  search: (query: string) => SessionMeta[];
  /** Snippet of the matching message, when the hit came from content. */
  snippetFor: (session: SessionMeta) => string | undefined;
}

/**
 * 使用 FlexSearch 实现会话全文搜索
 * 索引会话元数据（标题、摘要、项目目录等）
 */
export function useSessionSearch({
  sessions,
  providerFilter,
  contentHits,
}: UseSessionSearchOptions): UseSessionSearchResult {
  const filteredByProvider = useMemo(() => {
    if (providerFilter === "all") return sessions;
    return sessions.filter((s) => s.providerId === providerFilter);
  }, [sessions, providerFilter]);

  const index = useMemo(() => {
    const nextIndex = new FlexSearch.Index({
      tokenize: "full",
      resolution: 9,
    });

    filteredByProvider.forEach((session, idx) => {
      const metaContent = [
        session.sessionId,
        session.title,
        session.summary,
        session.projectDir,
        session.sourcePath,
      ]
        .filter(Boolean)
        .join(" ");

      nextIndex.add(idx, metaContent);
    });

    return nextIndex;
  }, [filteredByProvider]);

  const search = useCallback(
    (query: string): SessionMeta[] => {
      const needle = query.trim();

      if (!needle) {
        return [...filteredByProvider].sort((a, b) => {
          const aTs = a.lastActiveAt ?? a.createdAt ?? 0;
          const bTs = b.lastActiveAt ?? b.createdAt ?? 0;
          return bTs - aTs;
        });
      }

      const results = index.search(needle, {
        limit: filteredByProvider.length,
      }) as number[];

      const metaMatches = results.map((idx) => filteredByProvider[idx]);
      if (!contentHits || contentHits.size === 0) return metaMatches;
      // Metadata matches first, then sessions found by message content.
      const seen = new Set(metaMatches);
      const contentMatches = filteredByProvider.filter(
        (session) =>
          !seen.has(session) &&
          contentHits.has(contentKey(session.providerId, session.sourcePath)),
      );
      return [...metaMatches, ...contentMatches];
    },
    [index, filteredByProvider, contentHits],
  );

  const snippetFor = useCallback(
    (session: SessionMeta) =>
      contentHits?.get(contentKey(session.providerId, session.sourcePath))
        ?.snippet,
    [contentHits],
  );

  return { search, snippetFor };
}
