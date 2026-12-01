import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  useSessionContentSearch,
  useSessionSearch,
} from "@/hooks/useSessionSearch";
import type { SessionMeta } from "@/types";
import type { AppId } from "@/lib/api/types";
import {
  getSessionDirectoryGroupKey,
  getSessionKey,
  groupSessionsByProviderAndDirectory,
} from "./utils";

const SESSION_LIST_VIEW_MODE_STORAGE_KEY =
  "cc-switch.sessionManager.listViewMode";
const SESSION_GROUP_EXPANSION_STORAGE_KEY =
  "cc-switch.sessionManager.groupExpansionState";

/** REF-27: every app with sessions (all but Claude Desktop), from AppId. */
export type ProviderFilter = "all" | Exclude<AppId, "claude-desktop">;

export type SessionListViewMode = "flat" | "grouped";

type SessionGroupExpansionState = {
  expandedProviderIds: Set<string>;
  expandedDirectoryKeys: Set<string>;
};

const emptyExpansionState = (): SessionGroupExpansionState => ({
  expandedProviderIds: new Set(),
  expandedDirectoryKeys: new Set(),
});

const readInitialSessionListViewMode = (): SessionListViewMode => {
  if (typeof window === "undefined") return "flat";
  const stored = window.localStorage.getItem(
    SESSION_LIST_VIEW_MODE_STORAGE_KEY,
  );
  return stored === "grouped" || stored === "flat" ? stored : "flat";
};

const readStringArray = (value: unknown): string[] =>
  Array.isArray(value)
    ? value.filter((item: unknown): item is string => typeof item === "string")
    : [];

const readInitialSessionGroupExpansionState =
  (): SessionGroupExpansionState => {
    if (typeof window === "undefined") return emptyExpansionState();

    try {
      const stored = window.localStorage.getItem(
        SESSION_GROUP_EXPANSION_STORAGE_KEY,
      );
      const parsed: unknown = stored ? JSON.parse(stored) : null;

      if (!parsed || typeof parsed !== "object") {
        return emptyExpansionState();
      }

      const record = parsed as Record<string, unknown>;
      return {
        expandedProviderIds: new Set(
          readStringArray(record.expandedProviderIds),
        ),
        expandedDirectoryKeys: new Set(
          readStringArray(record.expandedDirectoryKeys),
        ),
      };
    } catch {
      return emptyExpansionState();
    }
  };

const serializeSessionGroupExpansionState = (
  expandedProviderGroups: Set<string>,
  expandedDirectoryGroups: Set<string>,
) =>
  JSON.stringify({
    expandedProviderIds: Array.from(expandedProviderGroups).sort(),
    expandedDirectoryKeys: Array.from(expandedDirectoryGroups).sort(),
  });

/** Keep only allowed values; returns `current` itself when nothing changed. */
export const filterSetToAllowedValues = (
  current: Set<string>,
  allowedValues: Set<string>,
) => {
  let changed = false;
  const next = new Set<string>();

  current.forEach((value) => {
    if (allowedValues.has(value)) {
      next.add(value);
    } else {
      changed = true;
    }
  });

  return changed ? next : current;
};

const toggleInSet = (current: Set<string>, value: string) => {
  const next = new Set(current);
  if (next.has(value)) {
    next.delete(value);
  } else {
    next.add(value);
  }
  return next;
};

interface UseSessionListStateOptions {
  appId: string;
  sessions: SessionMeta[];
  isLoading: boolean;
}

/**
 * REF-16: search / provider filter / flat-vs-grouped view, the persisted
 * group expansion state and the currently selected session.
 */
export function useSessionListState({
  appId,
  sessions,
  isLoading,
}: UseSessionListStateOptions) {
  const { t } = useTranslation();
  const [search, setSearch] = useState("");
  const [providerFilter, setProviderFilter] = useState<ProviderFilter>(
    appId as ProviderFilter,
  );
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [listViewMode, setListViewMode] = useState<SessionListViewMode>(
    readInitialSessionListViewMode,
  );
  const [initialGroupExpansionState] = useState(
    readInitialSessionGroupExpansionState,
  );
  const [expandedProviderGroups, setExpandedProviderGroups] = useState<
    Set<string>
  >(() => initialGroupExpansionState.expandedProviderIds);
  const [expandedDirectoryGroups, setExpandedDirectoryGroups] = useState<
    Set<string>
  >(() => initialGroupExpansionState.expandedDirectoryKeys);

  // 使用 FlexSearch 全文搜索
  const { hits: contentHits, isSearching: isContentSearching } =
    useSessionContentSearch(search);
  const { search: searchSessions, snippetFor } = useSessionSearch({
    sessions,
    providerFilter,
    contentHits,
  });

  const filteredSessions = useMemo(() => {
    return searchSessions(search);
  }, [searchSessions, search]);

  const groupedSessions = useMemo(
    () =>
      groupSessionsByProviderAndDirectory(
        filteredSessions,
        t("sessionManager.unknownDirectory"),
      ),
    [filteredSessions, t],
  );

  const validGroupExpansionKeys = useMemo(
    () => ({
      providerIds: new Set(sessions.map((session) => session.providerId)),
      directoryKeys: new Set(
        sessions.map((session) =>
          getSessionDirectoryGroupKey(session.providerId, session.projectDir),
        ),
      ),
    }),
    [sessions],
  );

  useEffect(() => {
    window.localStorage.setItem(
      SESSION_LIST_VIEW_MODE_STORAGE_KEY,
      listViewMode,
    );
  }, [listViewMode]);

  useEffect(() => {
    window.localStorage.setItem(
      SESSION_GROUP_EXPANSION_STORAGE_KEY,
      serializeSessionGroupExpansionState(
        expandedProviderGroups,
        expandedDirectoryGroups,
      ),
    );
  }, [expandedDirectoryGroups, expandedProviderGroups]);

  useEffect(() => {
    if (isLoading) return;

    setExpandedProviderGroups((current) =>
      filterSetToAllowedValues(current, validGroupExpansionKeys.providerIds),
    );
    setExpandedDirectoryGroups((current) =>
      filterSetToAllowedValues(current, validGroupExpansionKeys.directoryKeys),
    );
  }, [isLoading, validGroupExpansionKeys]);

  useEffect(() => {
    if (filteredSessions.length === 0) {
      setSelectedKey(null);
      return;
    }
    const exists = selectedKey
      ? filteredSessions.some(
          (session) => getSessionKey(session) === selectedKey,
        )
      : false;
    if (!exists) {
      setSelectedKey(getSessionKey(filteredSessions[0]));
    }
  }, [filteredSessions, selectedKey]);

  const selectedSession = useMemo(() => {
    if (!selectedKey) return null;
    return (
      filteredSessions.find(
        (session) => getSessionKey(session) === selectedKey,
      ) || null
    );
  }, [filteredSessions, selectedKey]);

  const toggleProviderGroup = useCallback((providerId: string) => {
    setExpandedProviderGroups((current) => toggleInSet(current, providerId));
  }, []);

  const toggleDirectoryGroup = useCallback((directoryKey: string) => {
    setExpandedDirectoryGroups((current) => toggleInSet(current, directoryKey));
  }, []);

  const collapseAllGroups = useCallback(() => {
    setExpandedProviderGroups(new Set());
    setExpandedDirectoryGroups(new Set());
  }, []);

  return {
    search,
    snippetFor,
    isContentSearching,
    setSearch,
    providerFilter,
    setProviderFilter,
    listViewMode,
    setListViewMode,
    filteredSessions,
    groupedSessions,
    expandedProviderGroups,
    expandedDirectoryGroups,
    toggleProviderGroup,
    toggleDirectoryGroup,
    collapseAllGroups,
    selectedKey,
    setSelectedKey,
    selectedSession,
  };
}

export type SessionListState = ReturnType<typeof useSessionListState>;
