import {
  RefreshCw,
  Search,
  Trash2,
  X,
  CheckSquare,
  ListTree,
  List,
  ChevronsDownUp,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@/components/ui/select";
import { CardTitle } from "@/components/ui/card";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { ProviderIcon } from "@/components/ProviderIcon";
import { getProviderIconName } from "./utils";
import type {
  ProviderFilter,
  SessionListViewMode,
} from "./useSessionListState";
import { useTranslation } from "react-i18next";
import type {
  SessionListProps,
  UseSessionListViewResult,
} from "./useSessionListView";

type SessionListHeaderProps = Pick<
  UseSessionListViewResult,
  | "isSearchOpen"
  | "setIsSearchOpen"
  | "searchInputRef"
  | "search"
  | "setSearch"
  | "providerFilter"
  | "setProviderFilter"
  | "listViewMode"
  | "setListViewMode"
  | "filteredSessions"
  | "handleCollapseAllGroups"
  | "selectionMode"
  | "enterSelectionMode"
  | "exitSelectionMode"
  | "deletableFilteredSessions"
  | "selectedDeletableSessions"
  | "allFilteredSelected"
  | "handleToggleSelectAll"
  | "clearSelection"
> &
  Pick<
    SessionListProps,
    "isDeleting" | "isBatchDeleting" | "onRefresh" | "onBatchDelete"
  > & { listViewModeLabel: string };

/** REF-26: presentational part of `SessionList`. */
export function SessionListHeader({
  isSearchOpen,
  setIsSearchOpen,
  searchInputRef,
  search,
  setSearch,
  providerFilter,
  setProviderFilter,
  listViewMode,
  setListViewMode,
  filteredSessions,
  handleCollapseAllGroups,
  selectionMode,
  enterSelectionMode,
  exitSelectionMode,
  deletableFilteredSessions,
  selectedDeletableSessions,
  allFilteredSelected,
  handleToggleSelectAll,
  clearSelection,
  isDeleting,
  isBatchDeleting,
  onRefresh,
  onBatchDelete,
  listViewModeLabel,
}: SessionListHeaderProps) {
  const { t } = useTranslation();
  return (
    <>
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
                      <ProviderIcon icon="opencode" name="opencode" size={14} />
                      <span>OpenCode</span>
                    </div>
                  </SelectItem>
                  <SelectItem value="openclaw">
                    <div className="flex items-center gap-2">
                      <ProviderIcon icon="openclaw" name="openclaw" size={14} />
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
    </>
  );
}
