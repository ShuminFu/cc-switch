import { useEffect, useMemo, useState } from "react";
import {
  sessionsApi,
  type SessionSearchHit,
  type SessionSearchStatus,
} from "@/lib/api/sessions";
import { useDebouncedValue } from "@/hooks/useDebouncedValue";

/** Session key as built by `getSessionKey` in components/sessions/utils. */
export const searchHitKey = (hit: SessionSearchHit) =>
  `${hit.providerId}:${hit.sessionId}:${hit.sourcePath}`;

export const sessionSearchStatusKey = ["sessions", "search-status"] as const;

interface SearchState {
  query: string;
  hits: SessionSearchHit[];
  status?: SessionSearchStatus;
}

/**
 * UX-11: searches message content through the backend full-text index.
 * Returns the hits keyed by session key, in rank order. Errors (e.g. the
 * backend is unavailable) just yield no content hits.
 */
export function useSessionContentSearch(query: string) {
  const trimmed = query.trim();
  const debounced = useDebouncedValue(trimmed, 200);
  const [result, setResult] = useState<SearchState>({ query: "", hits: [] });

  useEffect(() => {
    if (!debounced) {
      setResult({ query: "", hits: [] });
      return;
    }
    let cancelled = false;
    sessionsApi
      .search(debounced, 200)
      .then((r) => {
        if (!cancelled) {
          setResult({ query: debounced, hits: r.hits, status: r.status });
        }
      })
      .catch(() => {
        if (!cancelled) setResult({ query: debounced, hits: [] });
      });
    return () => {
      cancelled = true;
    };
  }, [debounced]);

  const hits = useMemo(() => {
    const map = new Map<string, SessionSearchHit>();
    // Only show hits for the text currently typed.
    if (!trimmed || result.query !== trimmed) return map;
    for (const hit of result.hits) map.set(searchHitKey(hit), hit);
    return map;
  }, [result, trimmed]);

  return {
    hits,
    status: result.status,
    isSearching: trimmed.length > 0 && result.query !== trimmed,
  };
}
