import { useMemo } from "react";
import { useQueries, useQuery } from "@tanstack/react-query";
import type { TFunction } from "i18next";
import type { McpServer, Provider, SessionMeta, VisibleApps } from "@/types";
import type { AppId } from "@/lib/api";
import { providersApi } from "@/lib/api/providers";
import { promptsApi, type Prompt } from "@/lib/api/prompts";
import { sessionsApi } from "@/lib/api/sessions";
import type { InstalledSkill } from "@/lib/api/skills";
import { queryKeys } from "@/lib/query/keys";
import { useSessionsQuery } from "@/lib/query";
import { useInstalledSkills } from "@/hooks/useSkills";
import { useAllMcpServers } from "@/hooks/useMcp";
import { useDebouncedValue } from "@/hooks/useDebouncedValue";
import { getSessionKey } from "@/components/sessions/utils";
import {
  GlobalSearchIndex,
  mergeSessionHits,
  type SearchDocument,
  type SearchResults,
} from "@/lib/search/globalSearch";
import { APP_ORDER } from "./paletteActions";

/** Apps with a prompt (memory file) manager. */
const PROMPT_APPS: readonly AppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
];

export interface ProviderSearchData {
  app: AppId;
  provider: Provider;
}
export interface PromptSearchData {
  app: AppId;
  prompt: Prompt;
}

export interface SessionSearchData {
  session: Pick<SessionMeta, "providerId" | "sessionId" | "sourcePath">;
  key: string;
}

const appLabel = (t: TFunction, app: string) => {
  const key = `apps.${app}`;
  const label = t(key);
  return label === key ? app : label;
};

/** Pure document builders, shared with the tests. */
export function providerDocuments(
  t: TFunction,
  app: AppId,
  providers: Record<string, Provider>,
): SearchDocument<ProviderSearchData>[] {
  return Object.values(providers).map((provider) => ({
    type: "provider",
    id: `${app}:${provider.id}`,
    title: provider.name,
    subtitle: appLabel(t, app),
    preview: [provider.notes, provider.websiteUrl].filter(Boolean).join("\n"),
    keywords: [app],
    data: { app, provider },
  }));
}

export function sessionDocuments(
  t: TFunction,
  sessions: readonly SessionMeta[],
): SearchDocument<SessionSearchData>[] {
  return sessions.map((session) => ({
    type: "session",
    id: getSessionKey(session),
    title: session.title || session.sessionId,
    subtitle: [appLabel(t, session.providerId), session.projectDir]
      .filter(Boolean)
      .join(" · "),
    preview: session.summary,
    keywords: [session.sessionId, session.providerId],
    timestamp: session.lastActiveAt ?? session.createdAt,
    data: { session, key: getSessionKey(session) },
  }));
}

export function promptDocuments(
  t: TFunction,
  app: AppId,
  prompts: Record<string, Prompt>,
): SearchDocument<PromptSearchData>[] {
  return Object.values(prompts).map((prompt) => ({
    type: "prompt",
    id: `${app}:${prompt.id}`,
    title: prompt.name,
    subtitle: appLabel(t, app),
    preview: prompt.description || prompt.content,
    data: { app, prompt },
  }));
}

export function skillDocuments(
  skills: readonly InstalledSkill[],
): SearchDocument<InstalledSkill>[] {
  return skills.map((skill) => ({
    type: "skill",
    id: skill.id,
    title: skill.name,
    subtitle: [skill.repoOwner, skill.repoName].filter(Boolean).join("/"),
    preview: skill.description,
    keywords: [skill.directory],
    data: skill,
  }));
}

export function mcpDocuments(
  servers: Record<string, McpServer>,
): SearchDocument<McpServer>[] {
  return Object.values(servers).map((server) => ({
    type: "mcp",
    id: server.id,
    title: server.name || server.id,
    subtitle: server.tags?.join(", "),
    preview: server.description,
    keywords: [server.id],
    data: server,
  }));
}

/**
 * Loads the searchable entities while the palette is open and returns the
 * grouped matches for `query`. Session transcripts come from the backend FTS
 * index (debounced).
 */
export function useGlobalSearch(
  t: TFunction,
  query: string,
  visibleApps: VisibleApps,
  enabled: boolean,
): { results: SearchResults; isSearchingTranscripts: boolean } {
  const apps = APP_ORDER.filter((app) => visibleApps[app]);

  const providerQueries = useQueries({
    queries: apps.map((app) => ({
      queryKey: queryKeys.globalSearch.providers(app),
      queryFn: () => providersApi.getAll(app),
      enabled,
      staleTime: 30_000,
    })),
  });
  const promptApps = apps.filter((app) => PROMPT_APPS.includes(app));
  const promptQueries = useQueries({
    queries: promptApps.map((app) => ({
      queryKey: queryKeys.globalSearch.prompts(app),
      queryFn: () => promptsApi.getPrompts(app),
      enabled,
      staleTime: 30_000,
    })),
  });
  const { data: sessions } = useSessionsQuery();
  const { data: skills } = useInstalledSkills();
  const { data: mcpServers } = useAllMcpServers();

  // Query results keep their reference until refetched; the stamps change
  // exactly when one of them does.
  const appsKey = apps.join(",");
  const providerStamp = providerQueries.map((q) => q.dataUpdatedAt).join(",");
  const promptStamp = promptQueries.map((q) => q.dataUpdatedAt).join(",");

  const index = useMemo(
    () => {
      const docs: SearchDocument[] = [];
      apps.forEach((app, i) => {
        const data = providerQueries[i]?.data;
        if (data) docs.push(...providerDocuments(t, app, data));
      });
      promptApps.forEach((app, i) => {
        const data = promptQueries[i]?.data;
        if (data) docs.push(...promptDocuments(t, app, data));
      });
      if (sessions) docs.push(...sessionDocuments(t, sessions));
      if (skills) docs.push(...skillDocuments(skills));
      if (mcpServers) docs.push(...mcpDocuments(mcpServers));
      return new GlobalSearchIndex(docs);
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [t, appsKey, providerStamp, promptStamp, sessions, skills, mcpServers],
  );

  const debounced = useDebouncedValue(query.trim(), 200);
  const transcriptQuery = useQuery({
    queryKey: queryKeys.globalSearch.sessionHits(debounced),
    queryFn: () => sessionsApi.search(debounced, undefined, 8),
    enabled: enabled && debounced.length >= 2,
    staleTime: 30_000,
  });

  const results = useMemo(() => {
    const local = index.search(query, 8);
    const hits = (transcriptQuery.data ?? []).map(
      (hit): SearchDocument<SessionSearchData> => {
        const key = getSessionKey(hit);
        const meta = sessions?.find((s) => getSessionKey(s) === key);
        return {
          type: "session",
          id: key,
          title: meta?.title || hit.sessionId,
          subtitle: [appLabel(t, hit.providerId), meta?.projectDir]
            .filter(Boolean)
            .join(" · "),
          preview: hit.snippet,
          data: { session: hit, key },
        };
      },
    );
    return debounced === query.trim()
      ? mergeSessionHits(local, hits, 8)
      : local;
  }, [index, query, debounced, transcriptQuery.data, sessions, t]);

  return {
    results,
    isSearchingTranscripts: transcriptQuery.isFetching,
  };
}
