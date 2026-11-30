import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  FolderOpen,
  MessageSquare,
  RefreshCw,
} from "lucide-react";
import type { SessionMeta, SessionProviderScanStatus } from "@/types";
import { Badge } from "@/components/ui/badge";
import { Checkbox } from "@/components/ui/checkbox";
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { ProviderIcon } from "@/components/ProviderIcon";
import { SessionItem } from "./SessionItem";
import type { SessionListViewMode } from "./useSessionPersistence";
import type {
  GroupSelectionState,
  SessionSelection,
} from "./useSessionSelection";
import {
  getProviderIconName,
  getProviderLabel,
  getSessionKey,
  groupSessionsByProviderAndDirectory,
  type SessionDirectoryGroup,
  type SessionProviderGroup,
} from "./utils";

interface SessionListProps {
  sessions: SessionMeta[];
  failedScans: SessionProviderScanStatus[];
  isLoading: boolean;
  listViewMode: SessionListViewMode;
  expandedProviderGroups: Set<string>;
  expandedDirectoryGroups: Set<string>;
  toggleProviderGroup: (providerId: string) => void;
  toggleDirectoryGroup: (directoryKey: string) => void;
  selection: SessionSelection;
  selectedKey: string | null;
  onSelect: (key: string) => void;
  search: string;
  searchSnippets: Map<string, string>;
}

/** Session list body: scan errors, then a flat or provider/directory tree. */
export function SessionList({
  sessions: filteredSessions,
  failedScans,
  isLoading,
  listViewMode,
  expandedProviderGroups,
  expandedDirectoryGroups,
  toggleProviderGroup,
  toggleDirectoryGroup,
  selection,
  selectedKey,
  onSelect,
  search,
  searchSnippets,
}: SessionListProps) {
  const { t } = useTranslation();
  const { selectionMode } = selection;

  const groupedSessions = useMemo(
    () =>
      groupSessionsByProviderAndDirectory(
        filteredSessions,
        t("sessionManager.unknownDirectory"),
      ),
    [filteredSessions, t],
  );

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
        searchSnippet={searchSnippets.get(sessionKey)}
        isChecked={selection.selectedSessionKeys.has(sessionKey)}
        isCheckDisabled={!session.sourcePath}
        onSelect={onSelect}
        onToggleChecked={(checked) =>
          selection.toggleSessionChecked(session, checked)
        }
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
          selection.toggleSessionGroupChecked(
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
          selection.toggleSessionGroupChecked(
            directoryGroup.sessions,
            !selectionState.isSelected,
          )
        }
      />
    );
  };

  return (
    <ScrollArea className="h-full">
      <div className="p-2">
        {failedScans.length > 0 && (
          <div
            role="alert"
            className="mb-2 flex items-start gap-2 rounded-md border border-amber-500/40 bg-amber-500/10 px-2 py-1.5 text-xs text-amber-700 dark:text-amber-300"
          >
            <AlertTriangle className="size-3.5 mt-0.5 shrink-0" />
            <div className="min-w-0 space-y-0.5">
              <p className="font-medium">
                {t("sessionManager.scanErrorsTitle")}
              </p>
              {failedScans.map((status) => (
                <p
                  key={status.providerId}
                  className="break-all"
                  title={status.error}
                >
                  <span className="font-mono">{status.providerId}</span>:{" "}
                  {status.error}
                </p>
              ))}
            </div>
          </div>
        )}
        {isLoading ? (
          <div className="flex items-center justify-center py-12">
            <RefreshCw className="size-5 animate-spin text-muted-foreground" />
          </div>
        ) : filteredSessions.length === 0 ? (
          <div className="flex flex-col items-center justify-center py-12 text-center">
            <MessageSquare className="size-8 text-muted-foreground/50 mb-2" />
            <p className="text-sm text-muted-foreground">
              {t("sessionManager.noSessions")}
            </p>
          </div>
        ) : listViewMode === "grouped" ? (
          <div className="space-y-2">
            {groupedSessions.map((providerGroup) => {
              const providerOpen = expandedProviderGroups.has(
                providerGroup.providerId,
              );
              const providerLabel = getProviderLabel(
                providerGroup.providerId,
                t,
              );
              const providerSelectionState = selection.getGroupSelectionState(
                providerGroup.sessions,
              );

              return (
                <Collapsible
                  key={providerGroup.providerId}
                  open={providerOpen}
                  onOpenChange={() =>
                    toggleProviderGroup(providerGroup.providerId)
                  }
                >
                  <div className="flex w-full items-center gap-2 rounded-md border bg-muted/40 px-2.5 py-2 transition-colors hover:bg-muted">
                    {renderProviderGroupCheckbox(
                      providerGroup,
                      providerLabel,
                      providerSelectionState,
                    )}
                    <CollapsibleTrigger asChild>
                      <button
                        type="button"
                        className="flex min-w-0 flex-1 items-center gap-2 text-left"
                        aria-label={t("sessionManager.toggleProviderGroup", {
                          provider: providerLabel,
                        })}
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
                    </CollapsibleTrigger>
                  </div>
                  <CollapsibleContent className="mt-1 space-y-1 pl-2">
                    {providerGroup.directories.map((directoryGroup) => {
                      const directoryOpen = expandedDirectoryGroups.has(
                        directoryGroup.key,
                      );
                      const directorySelectionState =
                        selection.getGroupSelectionState(
                          directoryGroup.sessions,
                        );

                      return (
                        <Collapsible
                          key={directoryGroup.key}
                          open={directoryOpen}
                          onOpenChange={() =>
                            toggleDirectoryGroup(directoryGroup.key)
                          }
                        >
                          <div className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground">
                            {renderDirectoryGroupCheckbox(
                              directoryGroup,
                              directorySelectionState,
                            )}
                            <CollapsibleTrigger asChild>
                              <button
                                type="button"
                                className="flex min-w-0 flex-1 items-center gap-2 text-left"
                                aria-label={t(
                                  "sessionManager.toggleDirectoryGroup",
                                  {
                                    directory: directoryGroup.label,
                                  },
                                )}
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
                                  <TooltipContent
                                    side="bottom"
                                    className="max-w-xs"
                                  >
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
                            </CollapsibleTrigger>
                          </div>
                          <CollapsibleContent className="mt-1 space-y-1 pl-3">
                            {directoryGroup.sessions.map((session) =>
                              renderSessionItem(session),
                            )}
                          </CollapsibleContent>
                        </Collapsible>
                      );
                    })}
                  </CollapsibleContent>
                </Collapsible>
              );
            })}
          </div>
        ) : (
          <div className="space-y-1">
            {filteredSessions.map((session) => renderSessionItem(session))}
          </div>
        )}
      </div>
    </ScrollArea>
  );
}
