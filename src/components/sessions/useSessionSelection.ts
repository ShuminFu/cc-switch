import { useCallback, useEffect, useMemo, useState } from "react";
import type { SessionMeta } from "@/types";
import { filterSetToAllowedValues } from "./useSessionPersistence";
import { getSessionKey } from "./utils";

export type GroupSelectionState = {
  checked: boolean | "indeterminate";
  isSelected: boolean;
  selectedCount: number;
  selectableCount: number;
};

const isDeletable = (session: SessionMeta) => Boolean(session.sourcePath);

/**
 * Batch-selection state of the session list. Only sessions with a source
 * path can be selected; selections of sessions that disappear, or (while in
 * selection mode) are hidden by the current filter, are dropped.
 */
export function useSessionSelection(
  sessions: SessionMeta[],
  filteredSessions: SessionMeta[],
) {
  const [selectedSessionKeys, setSelectedSessionKeys] = useState<Set<string>>(
    () => new Set(),
  );
  const [selectionMode, setSelectionMode] = useState(false);

  useEffect(() => {
    const validKeys = new Set(sessions.map(getSessionKey));
    setSelectedSessionKeys((current) =>
      filterSetToAllowedValues(current, validKeys),
    );
  }, [sessions]);

  const deletableFilteredSessions = useMemo(
    () => filteredSessions.filter(isDeletable),
    [filteredSessions],
  );

  const selectedDeletableSessions = useMemo(
    () =>
      sessions
        .filter((session) => selectedSessionKeys.has(getSessionKey(session)))
        .filter(isDeletable),
    [sessions, selectedSessionKeys],
  );

  useEffect(() => {
    if (!selectionMode) return;
    const visibleKeys = new Set(deletableFilteredSessions.map(getSessionKey));
    setSelectedSessionKeys((current) =>
      filterSetToAllowedValues(current, visibleKeys),
    );
  }, [deletableFilteredSessions, selectionMode]);

  const allFilteredSelected =
    deletableFilteredSessions.length > 0 &&
    deletableFilteredSessions.every((session) =>
      selectedSessionKeys.has(getSessionKey(session)),
    );

  const getGroupSelectionState = useCallback(
    (groupSessions: SessionMeta[]): GroupSelectionState => {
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
    },
    [selectedSessionKeys],
  );

  const setSessionsChecked = useCallback(
    (groupSessions: SessionMeta[], checked: boolean) => {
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
    },
    [],
  );

  const toggleSessionChecked = useCallback(
    (session: SessionMeta, checked: boolean) =>
      setSessionsChecked([session], checked),
    [setSessionsChecked],
  );

  const toggleSelectAll = () => {
    setSelectedSessionKeys((current) => {
      const next = new Set(current);
      deletableFilteredSessions.forEach((session) => {
        if (allFilteredSelected) {
          next.delete(getSessionKey(session));
        } else {
          next.add(getSessionKey(session));
        }
      });
      return next;
    });
  };

  const removeKeys = useCallback((keys: string[]) => {
    setSelectedSessionKeys((current) => {
      const next = new Set(current);
      keys.forEach((key) => next.delete(key));
      return next;
    });
  }, []);

  const clearSelection = useCallback(
    () => setSelectedSessionKeys(new Set()),
    [],
  );

  const enterSelectionMode = useCallback(() => setSelectionMode(true), []);

  const exitSelectionMode = useCallback(() => {
    setSelectionMode(false);
    setSelectedSessionKeys(new Set());
  }, []);

  return {
    selectedSessionKeys,
    selectionMode,
    deletableFilteredSessions,
    selectedDeletableSessions,
    allFilteredSelected,
    getGroupSelectionState,
    toggleSessionChecked,
    toggleSessionGroupChecked: setSessionsChecked,
    toggleSelectAll,
    removeKeys,
    clearSelection,
    enterSelectionMode,
    exitSelectionMode,
  };
}

export type SessionSelection = ReturnType<typeof useSessionSelection>;
