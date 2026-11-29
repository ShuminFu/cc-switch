import { useCallback, useEffect, useMemo, useState } from "react";
import type { SessionMeta } from "@/types";
import { filterSetToAllowedValues } from "./useSessionListState";
import { getSessionKey } from "./utils";

export type GroupSelectionState = {
  checked: boolean | "indeterminate";
  isSelected: boolean;
  selectedCount: number;
  selectableCount: number;
};

const isDeletable = (session: SessionMeta) => Boolean(session.sourcePath);

interface UseSessionSelectionOptions {
  /** Every loaded session (selection survives filter changes outside batch mode). */
  sessions: SessionMeta[];
  /** Sessions currently visible in the list. */
  filteredSessions: SessionMeta[];
}

/** REF-16: batch-selection state for the session list. */
export function useSessionSelection({
  sessions,
  filteredSessions,
}: UseSessionSelectionOptions) {
  const [selectedSessionKeys, setSelectedSessionKeys] = useState<Set<string>>(
    () => new Set(),
  );
  const [selectionMode, setSelectionMode] = useState(false);

  // Drop selections of sessions that no longer exist
  useEffect(() => {
    const validKeys = new Set(
      sessions.map((session) => getSessionKey(session)),
    );
    setSelectedSessionKeys((current) =>
      filterSetToAllowedValues(current, validKeys),
    );
  }, [sessions]);

  const deletableFilteredSessions = useMemo(
    () => filteredSessions.filter(isDeletable),
    [filteredSessions],
  );

  const selectedSessions = useMemo(
    () =>
      sessions.filter((session) =>
        selectedSessionKeys.has(getSessionKey(session)),
      ),
    [sessions, selectedSessionKeys],
  );

  const selectedDeletableSessions = useMemo(
    () => selectedSessions.filter(isDeletable),
    [selectedSessions],
  );

  // In batch mode, drop selections hidden by the current search / filter
  useEffect(() => {
    if (!selectionMode) return;

    const visibleKeys = new Set(
      deletableFilteredSessions.map((session) => getSessionKey(session)),
    );
    setSelectedSessionKeys((current) =>
      filterSetToAllowedValues(current, visibleKeys),
    );
  }, [deletableFilteredSessions, selectionMode]);

  const allFilteredSelected =
    deletableFilteredSessions.length > 0 &&
    deletableFilteredSessions.every((session) =>
      selectedSessionKeys.has(getSessionKey(session)),
    );

  const getGroupSelectionState = (
    groupSessions: SessionMeta[],
  ): GroupSelectionState => {
    const selectableSessions = groupSessions.filter(isDeletable);
    const selectedCount = selectableSessions.filter((session) =>
      selectedSessionKeys.has(getSessionKey(session)),
    ).length;
    const isSelected =
      selectableSessions.length > 0 &&
      selectedCount === selectableSessions.length;

    return {
      checked:
        selectedCount === 0 ? false : isSelected ? true : "indeterminate",
      isSelected,
      selectedCount,
      selectableCount: selectableSessions.length,
    };
  };

  const toggleSessionChecked = (session: SessionMeta, checked: boolean) => {
    if (!session.sourcePath) return;
    const key = getSessionKey(session);
    setSelectedSessionKeys((current) => {
      const next = new Set(current);
      if (checked) {
        next.add(key);
      } else {
        next.delete(key);
      }
      return next;
    });
  };

  const toggleSessionGroupChecked = (
    groupSessions: SessionMeta[],
    checked: boolean,
  ) => {
    const selectableSessions = groupSessions.filter(isDeletable);
    if (selectableSessions.length === 0) return;

    setSelectedSessionKeys((current) => {
      const next = new Set(current);
      selectableSessions.forEach((session) => {
        const sessionKey = getSessionKey(session);
        if (checked) {
          next.add(sessionKey);
        } else {
          next.delete(sessionKey);
        }
      });
      return next;
    });
  };

  const toggleSelectAll = () => {
    setSelectedSessionKeys((current) => {
      const next = new Set(current);
      if (allFilteredSelected) {
        deletableFilteredSessions.forEach((session) =>
          next.delete(getSessionKey(session)),
        );
      } else {
        deletableFilteredSessions.forEach((session) =>
          next.add(getSessionKey(session)),
        );
      }
      return next;
    });
  };

  const clearSelection = useCallback(() => {
    setSelectedSessionKeys(new Set());
  }, []);

  /** Unselect sessions by key (e.g. after they were deleted). */
  const deselectKeys = useCallback((keys: Iterable<string>) => {
    setSelectedSessionKeys((current) => {
      const next = new Set(current);
      for (const key of keys) next.delete(key);
      return next;
    });
  }, []);

  const enterSelectionMode = useCallback(() => setSelectionMode(true), []);

  const exitSelectionMode = useCallback(() => {
    setSelectionMode(false);
    setSelectedSessionKeys(new Set());
  }, []);

  return {
    selectionMode,
    enterSelectionMode,
    exitSelectionMode,
    selectedSessionKeys,
    deletableFilteredSessions,
    selectedDeletableSessions,
    allFilteredSelected,
    getGroupSelectionState,
    toggleSessionChecked,
    toggleSessionGroupChecked,
    toggleSelectAll,
    clearSelection,
    deselectKeys,
  };
}

export type SessionSelection = ReturnType<typeof useSessionSelection>;
