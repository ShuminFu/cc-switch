import { useMemo, useRef, useState } from "react";
import { observeElementRect, useVirtualizer } from "@tanstack/react-virtual";
import { useTranslation } from "react-i18next";
import {
  RefreshCw,
  Search,
  Trash2,
  MessageSquare,
  FolderOpen,
  X,
  CheckSquare,
  ListTree,
  List,
  ChevronDown,
  ChevronRight,
  ChevronsDownUp,
} from "lucide-react";
import type { SessionMeta } from "@/types";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@/components/ui/select";
import { Card, CardHeader, CardTitle, CardContent } from "@/components/ui/card";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { ProviderIcon } from "@/components/ProviderIcon";
import { SessionItem } from "./SessionItem";
import {
  getProviderIconName,
  getProviderLabel,
  getSessionKey,
  type SessionDirectoryGroup,
  type SessionProviderGroup,
} from "./utils";
import type {
  ProviderFilter,
  SessionListState,
  SessionListViewMode,
} from "./useSessionListState";
import type {
  GroupSelectionState,
  SessionSelection,
} from "./useSessionSelection";
import { QueryError } from "@/components/common/QueryState";

interface SessionListProps {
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
type SessionListRow =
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

/** REF-16: left pane — toolbar, batch-selection bar and the session list. */
export function SessionList({
  list,
  selection,
  isLoading,
  loadError,
  isDeleting,
  isBatchDeleting,
  onRefresh,
  onBatchDelete,
}: SessionListProps) {
  const { t } = useTranslation();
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

  const renderProviderRow = (
    providerGroup: SessionProviderGroup,
    providerOpen: boolean,
  ) => {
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

  const renderDirectoryRow = (
    directoryGroup: SessionDirectoryGroup,
    directoryOpen: boolean,
  ) => {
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

  const renderRow = (row: SessionListRow) => {
    switch (row.kind) {
      case "provider":
        return renderProviderRow(row.group, row.open);
      case "directory":
        return renderDirectoryRow(row.group, row.open);
      default:
        return row.depth > 0 ? (
          <div className="pl-5">{renderSessionItem(row.session)}</div>
        ) : (
          renderSessionItem(row.session)
        );
    }
  };

  const listViewModeLabel =
    listViewMode === "grouped"
      ? t("sessionManager.viewModeGrouped")
      : t("sessionManager.viewModeFlat");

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
        snippet={search ? snippetFor(session) : undefined}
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

  return (
    <Card className="flex flex-col flex-1 min-h-0 overflow-hidden">
      <CardHeader className="py-2 px-3 border-b">
        {isSearchOpen ? (
          <div className="flex items-center gap-2">
            <div className="relative flex-1">
              <Search className="absolute left-2.5 top-1/2 -translate-y-1/2 size-3.5 text-muted-foreground" />
              <Input
                aria-label={t("sessionManager.searchPlaceholder")}
                ref={searchInputRef}
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                placeholder={t("sessionManager.searchPlaceholder")}
                className="h-8 pl-8 pr-8 text-sm"
                // eslint-disable-next-line jsx-a11y/no-autofocus -- search box revealed by the user clicking search
                autoFocus
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    setIsSearchOpen(false);
                    setSearch("");
                  }
                }}
                onBlur={() => {
                  if (search.trim() === "") {
                    setIsSearchOpen(false);
                  }
                }}
              />
              <Button
                aria-label={t("a11y.remove")}
                variant="ghost"
                size="icon"
                className="absolute right-1 top-1/2 -translate-y-1/2 size-6"
                onClick={() => {
                  setIsSearchOpen(false);
                  setSearch("");
                }}
              >
                <X className="size-3" />
              </Button>
            </div>
            {selectionMode && (
              <Tooltip>
                <TooltipTrigger asChild>
                  <Button
                    variant="secondary"
                    size="icon"
                    className="size-7 bg-blue-50 text-blue-600 hover:bg-blue-100 dark:bg-blue-950/40 dark:text-blue-300 dark:hover:bg-blue-950/60"
                    aria-label={t("sessionManager.exitBatchModeTooltip")}
                    onClick={exitSelectionMode}
                  >
                    <CheckSquare className="size-3.5" />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>
                  {t("sessionManager.exitBatchModeTooltip")}
                </TooltipContent>
              </Tooltip>
            )}
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2 min-w-0">
                <CardTitle className="text-sm font-medium whitespace-nowrap">
                  {t("sessionManager.sessionList")}
                </CardTitle>
                <Badge variant="secondary" className="text-xs">
                  {filteredSessions.length}
                </Badge>
              </div>
              <div className="flex items-center gap-1 shrink-0">
                {(selectionMode || deletableFilteredSessions.length > 0) && (
                  <Tooltip>
                    <TooltipTrigger asChild>
                      <Button
                        variant={selectionMode ? "secondary" : "ghost"}
                        size="icon"
                        className={
                          selectionMode
                            ? "size-7 bg-blue-50 text-blue-600 hover:bg-blue-100 dark:bg-blue-950/40 dark:text-blue-300 dark:hover:bg-blue-950/60"
                            : "size-7"
                        }
                        aria-label={
                          selectionMode
                            ? t("sessionManager.exitBatchModeTooltip")
                            : t("sessionManager.manageBatchTooltip")
                        }
                        onClick={() => {
                          if (selectionMode) {
                            exitSelectionMode();
                          } else {
                            enterSelectionMode();
                          }
                        }}
                      >
                        <CheckSquare className="size-3.5" />
                      </Button>
                    </TooltipTrigger>
                    <TooltipContent>
                      {selectionMode
                        ? t("sessionManager.exitBatchModeTooltip")
                        : t("sessionManager.manageBatchTooltip")}
                    </TooltipContent>
                  </Tooltip>
                )}
                <Select
                  value={listViewMode}
                  onValueChange={(value) =>
                    setListViewMode(value as SessionListViewMode)
                  }
                >
                  <Tooltip>
                    <TooltipTrigger asChild>
                      <SelectTrigger
                        className="size-7 p-0 justify-center border-0 bg-transparent hover:bg-muted"
                        aria-label={t("sessionManager.viewModeTooltip")}
                      >
                        <span className="sr-only">
                          {t("sessionManager.viewModeTooltip")}
                        </span>
                        {listViewMode === "grouped" ? (
                          <ListTree className="size-3.5" />
                        ) : (
                          <List className="size-3.5" />
                        )}
                      </SelectTrigger>
                    </TooltipTrigger>
                    <TooltipContent>{listViewModeLabel}</TooltipContent>
                  </Tooltip>
                  <SelectContent className="w-40">
                    <SelectItem value="flat">
                      <div className="flex items-center gap-2">
                        <List className="size-3.5" />
                        <span>{t("sessionManager.viewModeFlat")}</span>
                      </div>
                    </SelectItem>
                    <SelectItem value="grouped">
                      <div className="flex items-center gap-2">
                        <ListTree className="size-3.5" />
                        <span>{t("sessionManager.viewModeGrouped")}</span>
                      </div>
                    </SelectItem>
                  </SelectContent>
                </Select>
                {listViewMode === "grouped" && (
                  <Tooltip>
                    <TooltipTrigger asChild>
                      <Button
                        variant="ghost"
                        size="icon"
                        className="size-7"
                        aria-label={t("sessionManager.collapseAllGroups")}
                        onClick={handleCollapseAllGroups}
                      >
                        <ChevronsDownUp className="size-3.5" />
                      </Button>
                    </TooltipTrigger>
                    <TooltipContent>
                      {t("sessionManager.collapseAllGroups")}
                    </TooltipContent>
                  </Tooltip>
                )}
                <Tooltip>
                  <TooltipTrigger asChild>
                    <Button
                      aria-label={t("a11y.search")}
                      variant="ghost"
                      size="icon"
                      className="size-7"
                      onClick={() => {
                        setIsSearchOpen(true);
                        setTimeout(() => searchInputRef.current?.focus(), 0);
                      }}
                    >
                      <Search className="size-3.5" />
                    </Button>
                  </TooltipTrigger>
                  <TooltipContent>
                    {t("sessionManager.searchSessions")}
                  </TooltipContent>
                </Tooltip>

                <Select
                  value={providerFilter}
                  onValueChange={(value) =>
                    setProviderFilter(value as ProviderFilter)
                  }
                >
                  <Tooltip>
                    <TooltipTrigger asChild>
                      <SelectTrigger
                        className="size-7 p-0 justify-center border-0 bg-transparent hover:bg-muted"
                        aria-label={t("sessionManager.providerFilterTooltip")}
                      >
                        <span className="sr-only">
                          {t("sessionManager.providerFilterTooltip")}
                        </span>
                        <ProviderIcon
                          icon={
                            providerFilter === "all"
                              ? "apps"
                              : getProviderIconName(providerFilter)
                          }
                          name={providerFilter}
                          size={14}
                        />
                      </SelectTrigger>
                    </TooltipTrigger>
                    <TooltipContent>
                      {providerFilter === "all"
                        ? t("sessionManager.providerFilterAll")
                        : providerFilter}
                    </TooltipContent>
                  </Tooltip>
                  <SelectContent>
                    <SelectItem value="all">
                      <div className="flex items-center gap-2">
                        <ProviderIcon icon="apps" name="all" size={14} />
                        <span>{t("sessionManager.providerFilterAll")}</span>
                      </div>
                    </SelectItem>
                    <SelectItem value="codex">
                      <div className="flex items-center gap-2">
                        <ProviderIcon icon="openai" name="codex" size={14} />
                        <span>Codex</span>
                      </div>
                    </SelectItem>
                    <SelectItem value="grokbuild">
                      <div className="flex items-center gap-2">
                        <ProviderIcon icon="grok" name="grokbuild" size={14} />
                        <span>Grok Build</span>
                      </div>
                    </SelectItem>
                    <SelectItem value="claude">
                      <div className="flex items-center gap-2">
                        <ProviderIcon icon="claude" name="claude" size={14} />
                        <span>Claude Code</span>
                      </div>
                    </SelectItem>
                    <SelectItem value="opencode">
                      <div className="flex items-center gap-2">
                        <ProviderIcon
                          icon="opencode"
                          name="opencode"
                          size={14}
                        />
                        <span>OpenCode</span>
                      </div>
                    </SelectItem>
                    <SelectItem value="openclaw">
                      <div className="flex items-center gap-2">
                        <ProviderIcon
                          icon="openclaw"
                          name="openclaw"
                          size={14}
                        />
                        <span>OpenClaw</span>
                      </div>
                    </SelectItem>
                    <SelectItem value="gemini">
                      <div className="flex items-center gap-2">
                        <ProviderIcon icon="gemini" name="gemini" size={14} />
                        <span>Gemini CLI</span>
                      </div>
                    </SelectItem>
                  </SelectContent>
                </Select>

                <Tooltip>
                  <TooltipTrigger asChild>
                    <Button
                      aria-label={t("a11y.refresh")}
                      variant="ghost"
                      size="icon"
                      className="size-7"
                      onClick={onRefresh}
                    >
                      <RefreshCw className="size-3.5" />
                    </Button>
                  </TooltipTrigger>
                  <TooltipContent>{t("common.refresh")}</TooltipContent>
                </Tooltip>
              </div>
            </div>
            {selectionMode && (
              <div className="grid gap-3 rounded-md border bg-muted/40 px-3 py-2.5">
                <div className="flex items-center gap-2 text-xs text-muted-foreground">
                  <Badge variant="outline" className="text-xs">
                    {t("sessionManager.selectedCount", {
                      count: selectedDeletableSessions.length,
                    })}
                  </Badge>
                  <span className="truncate">
                    {t("sessionManager.batchModeHint")}
                  </span>
                </div>
                <div className="grid gap-3 min-[520px]:grid-cols-[minmax(0,1fr)_auto] min-[520px]:items-center">
                  <div className="flex flex-wrap items-center gap-2">
                    {deletableFilteredSessions.length > 0 && (
                      <Button
                        variant="ghost"
                        size="sm"
                        className="h-7 px-2.5 text-xs whitespace-nowrap"
                        onClick={handleToggleSelectAll}
                      >
                        {allFilteredSelected
                          ? t("sessionManager.clearFilteredSelection")
                          : t("sessionManager.selectAllFiltered")}
                      </Button>
                    )}
                    <Button
                      variant="ghost"
                      size="sm"
                      className="h-7 px-2.5 text-xs whitespace-nowrap"
                      onClick={clearSelection}
                    >
                      {t("sessionManager.clearSelection")}
                    </Button>
                  </div>
                  <Button
                    variant="destructive"
                    size="sm"
                    className="h-7 gap-1.5 px-2.5 whitespace-nowrap justify-self-start min-[520px]:justify-self-end"
                    onClick={onBatchDelete}
                    disabled={
                      isDeleting || selectedDeletableSessions.length === 0
                    }
                  >
                    <Trash2 className="size-3.5" />
                    <span className="text-xs">
                      {isBatchDeleting
                        ? t("sessionManager.batchDeleting")
                        : t("sessionManager.deleteSelected")}
                    </span>
                  </Button>
                </div>
              </div>
            )}
          </div>
        )}
      </CardHeader>
      <CardContent className="flex-1 min-h-0 p-0">
        <div
          ref={scrollRef}
          className="h-full overflow-y-auto"
          data-testid="session-list-scroll"
        >
          <div className="p-2">
            {loadError !== undefined ? (
              <QueryError error={loadError} onRetry={onRefresh} />
            ) : isLoading ? (
              <div className="flex items-center justify-center py-12">
                <RefreshCw className="size-5 animate-spin text-muted-foreground" />
              </div>
            ) : filteredSessions.length === 0 ? (
              <div className="flex flex-col items-center justify-center py-12 text-center">
                <MessageSquare className="size-8 text-muted-foreground/70 mb-2" />
                <p className="text-sm text-muted-foreground">
                  {t("sessionManager.noSessions")}
                </p>
              </div>
            ) : (
              <div
                className="relative w-full"
                style={{ height: virtualizer.getTotalSize() }}
                data-testid="session-list-rows"
              >
                {virtualizer.getVirtualItems().map((item) => {
                  const row = rows[item.index];
                  if (!row) return null;
                  return (
                    <div
                      key={item.key}
                      ref={virtualizer.measureElement}
                      data-index={item.index}
                      className="absolute left-0 top-0 w-full pb-1"
                      style={{ transform: `translateY(${item.start}px)` }}
                    >
                      {renderRow(row)}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      </CardContent>
    </Card>
  );
}
