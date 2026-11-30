import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useSessionSearch } from "@/hooks/useSessionSearch";
import { sessionsApi } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import type { SessionMeta } from "@/types";
import { getSessionKey } from "./utils";

export type ProviderFilter =
  | "all"
  | "codex"
  | "grokbuild"
  | "claude"
  | "opencode"
  | "openclaw"
  | "gemini"
  | "hermes";

/**
 * Search and provider filtering of the session list.
 *
 * Local metadata search (FlexSearch) answers immediately; the backend
 * full-text search (titles / directories / transcripts, SQLite FTS5) runs on
 * the debounced query and its hits are ranked first, followed by the local
 * matches it did not return (CCS-305).
 */
export function useSessionFilter(
  sessions: SessionMeta[],
  initialProvider: ProviderFilter,
  dataUpdatedAt: number,
) {
  const [search, setSearch] = useState("");
  const [providerFilter, setProviderFilter] =
    useState<ProviderFilter>(initialProvider);

  const { search: searchSessions } = useSessionSearch({
    sessions,
    providerFilter,
  });

  const [debouncedSearch, setDebouncedSearch] = useState("");
  useEffect(() => {
    const handle = window.setTimeout(
      () => setDebouncedSearch(search.trim()),
      250,
    );
    return () => window.clearTimeout(handle);
  }, [search]);
  const { data: backendHits } = useQuery({
    queryKey: queryKeys.sessionSearch(
      debouncedSearch,
      providerFilter,
      dataUpdatedAt,
    ),
    queryFn: () =>
      sessionsApi.search(
        debouncedSearch,
        providerFilter === "all" ? undefined : providerFilter,
      ),
    enabled: debouncedSearch.length >= 2,
    staleTime: 30_000,
    retry: false,
  });

  // Backend hits only apply once they belong to the query on screen.
  const needle = search.trim();
  const activeHits =
    needle && backendHits && debouncedSearch === needle ? backendHits : null;

  const searchSnippets = useMemo(() => {
    const snippets = new Map<string, string>();
    if (!activeHits) return snippets;
    for (const hit of activeHits) {
      if (!hit.snippet) continue;
      const session = sessions.find(
        (s) =>
          s.providerId === hit.providerId &&
          (s.sourcePath ?? "") === hit.sourcePath,
      );
      if (session && !snippets.has(getSessionKey(session))) {
        snippets.set(getSessionKey(session), hit.snippet);
      }
    }
    return snippets;
  }, [activeHits, sessions]);

  const filteredSessions = useMemo(() => {
    const local = searchSessions(search);
    if (!activeHits) return local;
    const bySource = new Map(
      sessions.map((session) => [
        `${session.providerId}:${session.sourcePath ?? ""}`,
        session,
      ]),
    );
    const seen = new Set<string>();
    const ranked: SessionMeta[] = [];
    const push = (session: SessionMeta | undefined) => {
      if (!session) return;
      const key = getSessionKey(session);
      if (seen.has(key)) return;
      seen.add(key);
      ranked.push(session);
    };
    for (const hit of activeHits) {
      push(bySource.get(`${hit.providerId}:${hit.sourcePath}`));
    }
    local.forEach(push);
    return ranked;
  }, [searchSessions, search, activeHits, sessions]);

  return {
    search,
    setSearch,
    providerFilter,
    setProviderFilter,
    searchSnippets,
    filteredSessions,
  };
}
