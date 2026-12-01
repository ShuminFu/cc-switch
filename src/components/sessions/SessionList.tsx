import { useMemo, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  RefreshCw,
  MessageSquare,
  FolderOpen,
  ChevronDown,
  ChevronRight,
} from "lucide-react";
import type { SessionMeta } from "@/types";
import { Badge } from "@/components/ui/badge";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { ProviderIcon } from "@/components/ProviderIcon";
import type { SessionListViewMode } from "@/hooks/useSessionFilters";
import { SessionItem } from "./SessionItem";
import type { SessionCost, SessionSearchHit } from "@/lib/api/sessions";
import {
  getProviderIconName,
  getProviderLabel,
  getSessionKey,
  type SessionDirectoryGroup,
  type SessionProviderGroup,
} from "./utils";
import { annotationFor, type AnnotationMap } from "./annotations";
import {
  VIRTUALIZE_AFTER,
  estimateRowSize,
  flattenSessions,
  type SessionRow,
} from "./sessionRows";

type GroupSelectionState = {
  checked: boolean | "indeterminate";
  isSelected: boolean;
  selectedCount: number;
  selectableCount: number;
};

interface SessionListProps {
  isLoading: boolean;
  filteredSessions: SessionMeta[];
  groupedSessions: SessionProviderGroup[];
  listViewMode: SessionListViewMode;
  expandedProviderGroups: Set<string>;
  expandedDirectoryGroups: Set<string>;
  toggleProviderGroup: (providerId: string) => void;
  toggleDirectoryGroup: (directoryKey: string) => void;
  selectedKey: string | null;
  setSelectedKey: (key: string) => void;
  selectionMode: boolean;
  search: string;
  /** UX-11: content-search hits by session key. */
  contentHits?: Map<string, SessionSearchHit>;
  /** UX-13: linked cost by session key. */
  costs?: Map<string, SessionCost>;
  /** AG-11: pins and tags by provider + session id. */
  annotations?: AnnotationMap;
  selectedSessionKeys: Set<string>;
  toggleSessionChecked: (session: SessionMeta, checked: boolean) => void;
  toggleSessionGroupChecked: (
    groupSessions: SessionMeta[],
    checked: boolean,
  ) => void;
}

/** Flat or provider/directory-grouped list of sessions. */
export function SessionList({
  isLoading,
  filteredSessions,
  groupedSessions,
  listViewMode,
  expandedProviderGroups,
  expandedDirectoryGroups,
  toggleProviderGroup,
  toggleDirectoryGroup,
  selectedKey,
  setSelectedKey,
  selectionMode,
  search,
  contentHits,
  costs,
  annotations,
  selectedSessionKeys,
  toggleSessionChecked,
  toggleSessionGroupChecked,
}: SessionListProps) {
  const { t } = useTranslation();

  const getGroupSelectionState = (
    groupSessions: SessionMeta[],
  ): GroupSelectionState => {
    const selectableSessions = groupSessions.filter((session) =>
      Boolean(session.sourcePath),
    );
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

  const renderSessionItem = (session: SessionMeta) => {
    const sessionKey = getSessionKey(session);
    const isSelected = selectedKey !== null && sessionKey === selectedKey;

    return (
      <SessionItem
        key={sessionKey}
        session={session}
        isSelected={isSelected}
        selectionMode={selectionMode}
        searchQuery={search}
        contentHit={contentHits?.get(sessionKey)}
        cost={costs?.get(sessionKey)}
        annotation={
          annotations ? annotationFor(annotations, session) : undefined
        }
        isChecked={selectedSessionKeys.has(sessionKey)}
        isCheckDisabled={!session.sourcePath}
        onSelect={setSelectedKey}
        onToggleChecked={(checked) => toggleSessionChecked(session, checked)}
      />
    );
  };

  const renderGroupSelectionBadge = (
    selectionState: GroupSelectionState,
    totalCount: number,
    variant: "secondary" | "outline",
  ) => (
    <Badge variant={variant} className="shrink-0 text-xs">
      {selectionMode
        ? `${selectionState.selectedCount}/${selectionState.selectableCount}`
        : totalCount}
    </Badge>
  );

  const renderProviderGroupCheckbox = (
    providerGroup: SessionProviderGroup,
    providerLabel: string,
    selectionState: GroupSelectionState,
  ) => {
    if (!selectionMode) return null;

    return (
      <Checkbox
        checked={selectionState.checked}
        disabled={selectionState.selectableCount === 0}
        aria-label={t("sessionManager.selectProviderGroupForBatch", {
          provider: providerLabel,
        })}
        onClick={(event) => event.stopPropagation()}
        onCheckedChange={() =>
          toggleSessionGroupChecked(
            providerGroup.sessions,
            !selectionState.isSelected,
          )
        }
      />
    );
  };

  const renderDirectoryGroupCheckbox = (
    directoryGroup: SessionDirectoryGroup,
    selectionState: GroupSelectionState,
  ) => {
    if (!selectionMode) return null;

    return (
      <Checkbox
        checked={selectionState.checked}
        disabled={selectionState.selectableCount === 0}
        aria-label={t("sessionManager.selectDirectoryGroupForBatch", {
          directory: directoryGroup.label,
        })}
        onClick={(event) => event.stopPropagation()}
        onCheckedChange={() =>
          toggleSessionGroupChecked(
            directoryGroup.sessions,
            !selectionState.isSelected,
          )
        }
      />
    );
  };

  const renderProviderHeader = (providerGroup: SessionProviderGroup) => {
    const providerOpen = expandedProviderGroups.has(providerGroup.providerId);
    const providerLabel = getProviderLabel(providerGroup.providerId, t);
    const providerSelectionState = getGroupSelectionState(
      providerGroup.sessions,
    );
    return (
      <div className="flex w-full items-center gap-2 rounded-md border bg-muted/40 px-2.5 py-2 transition-colors hover:bg-muted">
        {renderProviderGroupCheckbox(
          providerGroup,
          providerLabel,
          providerSelectionState,
        )}
        <button
          type="button"
          className="flex min-w-0 flex-1 items-center gap-2 text-left"
          aria-expanded={providerOpen}
          aria-label={t("sessionManager.toggleProviderGroup", {
            provider: providerLabel,
          })}
          onClick={() => toggleProviderGroup(providerGroup.providerId)}
        >
          {providerOpen ? (
            <ChevronDown className="size-3.5 shrink-0 text-muted-foreground" />
          ) : (
            <ChevronRight className="size-3.5 shrink-0 text-muted-foreground" />
          )}
          <ProviderIcon
            icon={getProviderIconName(providerGroup.providerId)}
            name={providerGroup.providerId}
            size={16}
          />
          <span className="min-w-0 flex-1 truncate text-sm font-medium">
            {providerLabel}
          </span>
          {renderGroupSelectionBadge(
            providerSelectionState,
            providerGroup.sessions.length,
            "secondary",
          )}
        </button>
      </div>
    );
  };

  const renderDirectoryHeader = (directoryGroup: SessionDirectoryGroup) => {
    const directoryOpen = expandedDirectoryGroups.has(directoryGroup.key);
    const directorySelectionState = getGroupSelectionState(
      directoryGroup.sessions,
    );
    return (
      <div className="ml-2 flex items-center gap-2 rounded-md px-2.5 py-1.5 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground">
        {renderDirectoryGroupCheckbox(directoryGroup, directorySelectionState)}
        <button
          type="button"
          className="flex min-w-0 flex-1 items-center gap-2 text-left"
          aria-expanded={directoryOpen}
          aria-label={t("sessionManager.toggleDirectoryGroup", {
            directory: directoryGroup.label,
          })}
          onClick={() => toggleDirectoryGroup(directoryGroup.key)}
        >
          {directoryOpen ? (
            <ChevronDown className="size-3.5 shrink-0" />
          ) : (
            <ChevronRight className="size-3.5 shrink-0" />
          )}
          <FolderOpen className="size-3.5 shrink-0" />
          <Tooltip>
            <TooltipTrigger asChild>
              <span className="min-w-0 flex-1 truncate text-xs font-medium">
                {directoryGroup.label}
              </span>
            </TooltipTrigger>
            <TooltipContent side="bottom" className="max-w-xs">
              <p className="font-mono text-xs break-all">
                {directoryGroup.projectDir ??
                  t("sessionManager.unknownDirectory")}
              </p>
            </TooltipContent>
          </Tooltip>
          {renderGroupSelectionBadge(
            directorySelectionState,
            directoryGroup.sessions.length,
            "outline",
          )}
        </button>
      </div>
    );
  };

  const renderRow = (row: SessionRow) => {
    switch (row.kind) {
      case "provider":
        return renderProviderHeader(row.group);
      case "directory":
        return renderDirectoryHeader(row.group);
      default:
        return row.depth === 0 ? (
          renderSessionItem(row.session)
        ) : (
          <div className="pl-5">{renderSessionItem(row.session)}</div>
        );
    }
  };

  // AX-04: flat rows (headers + sessions); long lists are virtualized.
  const rows = useMemo(
    () =>
      flattenSessions(
        listViewMode,
        filteredSessions,
        groupedSessions,
        expandedProviderGroups,
        expandedDirectoryGroups,
      ),
    [
      listViewMode,
      filteredSessions,
      groupedSessions,
      expandedProviderGroups,
      expandedDirectoryGroups,
    ],
  );
  const virtual = rows.length > VIRTUALIZE_AFTER;
  const scrollRef = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: virtual ? rows.length : 0,
    getScrollElement: () => scrollRef.current,
    estimateSize: (index) => estimateRowSize(rows[index]),
    getItemKey: (index) => rows[index]?.key ?? index,
    overscan: 12,
    initialRect: { width: 320, height: 800 },
  });

  let body: ReactNode;
  if (isLoading) {
    body = (
      <div className="flex items-center justify-center py-12">
        <RefreshCw className="size-5 animate-spin text-muted-foreground" />
      </div>
    );
  } else if (filteredSessions.length === 0) {
    body = (
      <div className="flex flex-col items-center justify-center py-12 text-center">
        <MessageSquare className="size-8 text-muted-foreground/50 mb-2" />
        <p className="text-sm text-muted-foreground">
          {t("sessionManager.noSessions")}
        </p>
      </div>
    );
  } else if (virtual) {
    body = (
      <div
        className="relative w-full"
        style={{ height: virtualizer.getTotalSize() }}
        data-virtualized="true"
      >
        {virtualizer.getVirtualItems().map((item) => (
          <div
            key={item.key}
            data-index={item.index}
            ref={virtualizer.measureElement}
            className="absolute left-0 top-0 w-full pb-1"
            style={{ transform: `translateY(${item.start}px)` }}
          >
            {renderRow(rows[item.index])}
          </div>
        ))}
      </div>
    );
  } else {
    body = (
      <div className="space-y-1">
        {rows.map((row) => (
          <div key={row.key}>{renderRow(row)}</div>
        ))}
      </div>
    );
  }

  return (
    <div
      ref={scrollRef}
      className="h-full overflow-y-auto p-2"
      data-testid="session-list"
    >
      {body}
    </div>
  );
}
