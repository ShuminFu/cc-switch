import { useTranslation } from "react-i18next";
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
import { Card, CardHeader, CardContent } from "@/components/ui/card";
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
import type { GroupSelectionState } from "./useSessionSelection";
import { QueryError } from "@/components/common/QueryState";
import {
  SessionListProps,
  SessionListRow,
  useSessionListView,
} from "./useSessionListView";
import { SessionListHeader } from "./SessionListHeader";

/** REF-16: left pane — toolbar, batch-selection bar and the session list. */
export function SessionList(props: SessionListProps) {
  const {
    isLoading,
    loadError,
    isDeleting,
    isBatchDeleting,
    onRefresh,
    onBatchDelete,
  } = props;
  const { t } = useTranslation();
  const {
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
  } = useSessionListView(props);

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
        <SessionListHeader
          isSearchOpen={isSearchOpen}
          setIsSearchOpen={setIsSearchOpen}
          searchInputRef={searchInputRef}
          search={search}
          setSearch={setSearch}
          providerFilter={providerFilter}
          setProviderFilter={setProviderFilter}
          listViewMode={listViewMode}
          setListViewMode={setListViewMode}
          filteredSessions={filteredSessions}
          handleCollapseAllGroups={handleCollapseAllGroups}
          selectionMode={selectionMode}
          enterSelectionMode={enterSelectionMode}
          exitSelectionMode={exitSelectionMode}
          deletableFilteredSessions={deletableFilteredSessions}
          selectedDeletableSessions={selectedDeletableSessions}
          allFilteredSelected={allFilteredSelected}
          handleToggleSelectAll={handleToggleSelectAll}
          clearSelection={clearSelection}
          isDeleting={isDeleting}
          isBatchDeleting={isBatchDeleting}
          onRefresh={onRefresh}
          onBatchDelete={onBatchDelete}
          listViewModeLabel={listViewModeLabel}
        />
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
