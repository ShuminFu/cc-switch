import { useMemo, useRef, useState } from "react";
import { observeElementRect, useVirtualizer } from "@tanstack/react-virtual";
import type { SessionMeta } from "@/types";
import {
  getSessionKey,
  type SessionDirectoryGroup,
  type SessionProviderGroup,
} from "./utils";
import type { SessionListState } from "./useSessionListState";
import type { SessionSelection } from "./useSessionSelection";

export interface SessionListProps {
  list: SessionListState;
  selection: SessionSelection;
  isLoading: boolean;
  /** UX-01: set when the session list failed to load (never shown as empty). */
  loadError?: unknown;
  isDeleting: boolean;
  isBatchDeleting: boolean;
  onRefresh: () => void;
  onBatchDelete: () => void;
}

/** PERF-12: a row of the virtualized list (flat sessions or grouped tree). */
export type SessionListRow =
  | {
      kind: "provider";
      key: string;
      group: SessionProviderGroup;
      open: boolean;
    }
  | {
      kind: "directory";
      key: string;
      group: SessionDirectoryGroup;
      open: boolean;
    }
  | { kind: "session"; key: string; session: SessionMeta; depth: number };

const FALLBACK_VIEWPORT_HEIGHT = 800;

/** Initial row heights (px); real heights are measured once rendered. */
const ROW_ESTIMATE: Record<SessionListRow["kind"], number> = {
  provider: 44,
  directory: 34,
  session: 64,
};

/** REF-26: state and handlers of `SessionList`. */
export function useSessionListView({ list, selection }: SessionListProps) {
  const [isSearchOpen, setIsSearchOpen] = useState(false);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const {
    search,
    snippetFor,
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
    collapseAllGroups: handleCollapseAllGroups,
    selectedKey,
    setSelectedKey,
  } = list;
  const {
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
    toggleSelectAll: handleToggleSelectAll,
    clearSelection,
  } = selection;

  // PERF-12: one flat row model for both views, rendered through a
  // virtualizer, so 5,000 sessions mount only the rows in view.
  const rows = useMemo<SessionListRow[]>(() => {
    if (listViewMode !== "grouped") {
      return filteredSessions.map((session) => ({
        kind: "session",
        key: getSessionKey(session),
        session,
        depth: 0,
      }));
    }
    const out: SessionListRow[] = [];
    for (const providerGroup of groupedSessions) {
      const providerOpen = expandedProviderGroups.has(providerGroup.providerId);
      out.push({
        kind: "provider",
        key: `p:${providerGroup.providerId}`,
        group: providerGroup,
        open: providerOpen,
      });
      if (!providerOpen) continue;
      for (const directoryGroup of providerGroup.directories) {
        const directoryOpen = expandedDirectoryGroups.has(directoryGroup.key);
        out.push({
          kind: "directory",
          key: `d:${directoryGroup.key}`,
          group: directoryGroup,
          open: directoryOpen,
        });
        if (!directoryOpen) continue;
        for (const session of directoryGroup.sessions) {
          out.push({
            kind: "session",
            key: getSessionKey(session),
            session,
            depth: 2,
          });
        }
      }
    }
    return out;
  }, [
    listViewMode,
    filteredSessions,
    groupedSessions,
    expandedProviderGroups,
    expandedDirectoryGroups,
  ]);

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (index) => ROW_ESTIMATE[rows[index]?.kind ?? "session"],
    getItemKey: (index) => rows[index]?.key ?? index,
    overscan: 8,
    // A container not laid out yet (hidden pane, jsdom) reports height 0,
    // which would render no rows at all; assume one screen until measured.
    observeElementRect: (instance, cb) =>
      observeElementRect(instance, (rect) =>
        cb(
          rect.height > 0
            ? rect
            : { width: rect.width, height: FALLBACK_VIEWPORT_HEIGHT },
        ),
      ),
  });

  return {
    isSearchOpen,
    setIsSearchOpen,
    searchInputRef,
    search,
    snippetFor,
    setSearch,
    providerFilter,
    setProviderFilter,
    listViewMode,
    setListViewMode,
    filteredSessions,
    toggleProviderGroup,
    toggleDirectoryGroup,
    handleCollapseAllGroups,
    selectedKey,
    setSelectedKey,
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
    handleToggleSelectAll,
    clearSelection,
    rows,
    scrollRef,
    virtualizer,
  };
}

export type UseSessionListViewResult = ReturnType<typeof useSessionListView>;
