import { useCallback, useEffect, useMemo, useState } from "react";
import type { SessionMeta } from "@/types";
import { getSessionDirectoryGroupKey } from "./utils";

export const SESSION_LIST_VIEW_MODE_STORAGE_KEY =
  "cc-switch.sessionManager.listViewMode";
export const SESSION_GROUP_EXPANSION_STORAGE_KEY =
  "cc-switch.sessionManager.groupExpansionState";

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

const stringsOf = (value: unknown): string[] =>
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
      const parsed = stored ? JSON.parse(stored) : null;

      if (!parsed || typeof parsed !== "object") {
        return emptyExpansionState();
      }

      return {
        expandedProviderIds: new Set(stringsOf(parsed.expandedProviderIds)),
        expandedDirectoryKeys: new Set(stringsOf(parsed.expandedDirectoryKeys)),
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

/** Returns `current` unchanged when every value is allowed (no re-render). */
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

/**
 * View mode (flat / grouped) and group expansion state of the session list,
 * persisted in localStorage. Expansion entries for providers or directories
 * that no longer have sessions are pruned once the list has loaded.
 */
export function useSessionPersistence(
  sessions: SessionMeta[],
  isLoading: boolean,
) {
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
    listViewMode,
    setListViewMode,
    expandedProviderGroups,
    expandedDirectoryGroups,
    toggleProviderGroup,
    toggleDirectoryGroup,
    collapseAllGroups,
  };
}
