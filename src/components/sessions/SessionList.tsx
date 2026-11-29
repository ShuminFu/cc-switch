import { useRef, useState } from "react";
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

interface SessionListProps {
  list: SessionListState;
  selection: SessionSelection;
  isLoading: boolean;
  isDeleting: boolean;
  isBatchDeleting: boolean;
  onRefresh: () => void;
  onBatchDelete: () => void;
}

/** REF-16: left pane — toolbar, batch-selection bar and the session list. */
export function SessionList({
  list,
  selection,
  isLoading,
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

  const listViewModeLabel =
    listViewMode === "grouped"
      ? t("sessionManager.viewModeGrouped", {
          defaultValue: "分类",
        })
      : t("sessionManager.viewModeFlat", {
          defaultValue: "列表",
        });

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
          defaultValue: "选择 {{provider}} 供应商分组内会话",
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
          defaultValue: "选择 {{directory}} 目录分组内会话",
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
                ref={searchInputRef}
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                placeholder={t("sessionManager.searchPlaceholder")}
                className="h-8 pl-8 pr-8 text-sm"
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
                    aria-label={t("sessionManager.exitBatchModeTooltip", {
                      defaultValue: "退出批量管理",
                    })}
                    onClick={exitSelectionMode}
                  >
                    <CheckSquare className="size-3.5" />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>
                  {t("sessionManager.exitBatchModeTooltip", {
                    defaultValue: "退出批量管理",
                  })}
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
                            ? t("sessionManager.exitBatchModeTooltip", {
                                defaultValue: "退出批量管理",
                              })
                            : t("sessionManager.manageBatchTooltip", {
                                defaultValue: "批量管理",
                              })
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
                        ? t("sessionManager.exitBatchModeTooltip", {
                            defaultValue: "退出批量管理",
                          })
                        : t("sessionManager.manageBatchTooltip", {
                            defaultValue: "批量管理",
                          })}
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
                        aria-label={t("sessionManager.viewModeTooltip", {
                          defaultValue: "查看方式",
                        })}
                      >
                        <span className="sr-only">
                          {t("sessionManager.viewModeTooltip", {
                            defaultValue: "查看方式",
                          })}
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
                        <span>
                          {t("sessionManager.viewModeFlat", {
                            defaultValue: "列表",
                          })}
                        </span>
                      </div>
                    </SelectItem>
                    <SelectItem value="grouped">
                      <div className="flex items-center gap-2">
                        <ListTree className="size-3.5" />
                        <span>
                          {t("sessionManager.viewModeGrouped", {
                            defaultValue: "分类",
                          })}
                        </span>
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
                        aria-label={t("sessionManager.collapseAllGroups", {
                          defaultValue: "全部收起",
                        })}
                        onClick={handleCollapseAllGroups}
                      >
                        <ChevronsDownUp className="size-3.5" />
                      </Button>
                    </TooltipTrigger>
                    <TooltipContent>
                      {t("sessionManager.collapseAllGroups", {
                        defaultValue: "全部收起",
                      })}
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
                        aria-label={t("sessionManager.providerFilterTooltip", {
                          defaultValue: "供应商筛选",
                        })}
                      >
                        <span className="sr-only">
                          {t("sessionManager.providerFilterTooltip", {
                            defaultValue: "供应商筛选",
                          })}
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
                      defaultValue: "已选 {{count}} 项",
                      count: selectedDeletableSessions.length,
                    })}
                  </Badge>
                  <span className="truncate">
                    {t("sessionManager.batchModeHint", {
                      defaultValue: "勾选要删除的会话",
                    })}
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
                          ? t("sessionManager.clearFilteredSelection", {
                              defaultValue: "取消全选",
                            })
                          : t("sessionManager.selectAllFiltered", {
                              defaultValue: "全选当前",
                            })}
                      </Button>
                    )}
                    <Button
                      variant="ghost"
                      size="sm"
                      className="h-7 px-2.5 text-xs whitespace-nowrap"
                      onClick={clearSelection}
                    >
                      {t("sessionManager.clearSelection", {
                        defaultValue: "清空已选",
                      })}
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
                        ? t("sessionManager.batchDeleting", {
                            defaultValue: "删除中...",
                          })
                        : t("sessionManager.deleteSelected", {
                            defaultValue: "批量删除",
                          })}
                    </span>
                  </Button>
                </div>
              </div>
            )}
          </div>
        )}
      </CardHeader>
      <CardContent className="flex-1 min-h-0 p-0">
        <ScrollArea className="h-full">
          <div className="p-2">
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
                  const providerSelectionState = getGroupSelectionState(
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
                            aria-label={t(
                              "sessionManager.toggleProviderGroup",
                              {
                                defaultValue:
                                  "展开或折叠 {{provider}} 供应商分组",
                                provider: providerLabel,
                              },
                            )}
                          >
                            {providerOpen ? (
                              <ChevronDown className="size-3.5 shrink-0 text-muted-foreground" />
                            ) : (
                              <ChevronRight className="size-3.5 shrink-0 text-muted-foreground" />
                            )}
                            <ProviderIcon
                              icon={getProviderIconName(
                                providerGroup.providerId,
                              )}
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
                            getGroupSelectionState(directoryGroup.sessions);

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
                                        defaultValue:
                                          "展开或折叠 {{directory}} 目录分组",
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
                                            t(
                                              "sessionManager.unknownDirectory",
                                              {
                                                defaultValue: "未知目录",
                                              },
                                            )}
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
      </CardContent>
    </Card>
  );
}
