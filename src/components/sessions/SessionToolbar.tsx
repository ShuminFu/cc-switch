import { useRef, useState } from "react";
import { SessionTrashButton } from "./SessionTrashButton";
import { useTranslation } from "react-i18next";
import {
  CheckSquare,
  ChevronsDownUp,
  List,
  ListTree,
  RefreshCw,
  Search,
  Settings2,
  X,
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
import { SessionBatchBar } from "./SessionBatchBar";
import { SessionProviderFilter } from "./SessionProviderFilter";
import type { ProviderFilter } from "./useSessionFilter";
import type { SessionListViewMode } from "./useSessionPersistence";
import type { SessionSelection } from "./useSessionSelection";

interface SessionToolbarProps {
  search: string;
  onSearchChange: (value: string) => void;
  sessionCount: number;
  selection: SessionSelection;
  listViewMode: SessionListViewMode;
  onListViewModeChange: (mode: SessionListViewMode) => void;
  onCollapseAllGroups: () => void;
  providerFilter: ProviderFilter;
  onProviderFilterChange: (filter: ProviderFilter) => void;
  onOpenSettings: () => void;
  onRefresh: () => void;
  onBatchDelete: () => void;
  isDeleting: boolean;
  isBatchDeleting: boolean;
}

/** Header of the session list: search, batch mode, view mode, filters. */
export function SessionToolbar({
  search,
  onSearchChange,
  sessionCount,
  selection,
  listViewMode,
  onListViewModeChange,
  onCollapseAllGroups,
  providerFilter,
  onProviderFilterChange,
  onOpenSettings,
  onRefresh,
  onBatchDelete,
  isDeleting,
  isBatchDeleting,
}: SessionToolbarProps) {
  const { t } = useTranslation();
  const [isSearchOpen, setIsSearchOpen] = useState(false);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const { selectionMode } = selection;
  const listViewModeLabel =
    listViewMode === "grouped"
      ? t("sessionManager.viewModeGrouped")
      : t("sessionManager.viewModeFlat");

  const closeSearch = () => {
    setIsSearchOpen(false);
    onSearchChange("");
  };

  if (isSearchOpen) {
    return (
      <div className="flex items-center gap-2">
        <div className="relative flex-1">
          <Search className="absolute left-2.5 top-1/2 -translate-y-1/2 size-3.5 text-muted-foreground" />
          <Input
            ref={searchInputRef}
            value={search}
            onChange={(event) => onSearchChange(event.target.value)}
            placeholder={t("sessionManager.searchPlaceholder")}
            className="h-8 pl-8 pr-8 text-sm"
            autoFocus
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                closeSearch();
              }
            }}
            onBlur={() => {
              if (search.trim() === "") {
                setIsSearchOpen(false);
              }
            }}
          />
          <Button
            aria-label={t("common.clear")}
            variant="ghost"
            size="icon"
            className="absolute right-1 top-1/2 -translate-y-1/2 size-6"
            onClick={closeSearch}
          >
            <X className="size-3" />
          </Button>
        </div>
        {selection.selectionMode && (
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                variant="secondary"
                size="icon"
                className="size-7 bg-blue-50 text-blue-600 hover:bg-blue-100 dark:bg-blue-950/40 dark:text-blue-300 dark:hover:bg-blue-950/60"
                aria-label={t("sessionManager.exitBatchModeTooltip")}
                onClick={selection.exitSelectionMode}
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
    );
  }

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <CardTitle className="text-sm font-medium whitespace-nowrap">
            {t("sessionManager.sessionList")}
          </CardTitle>
          <Badge variant="secondary" className="text-xs">
            {sessionCount}
          </Badge>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          {(selectionMode ||
            selection.deletableFilteredSessions.length > 0) && (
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
                      selection.exitSelectionMode();
                    } else {
                      selection.enterSelectionMode();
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
              onListViewModeChange(value as SessionListViewMode)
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
                  onClick={onCollapseAllGroups}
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
                aria-label={t("sessionManager.searchSessions")}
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

          <SessionProviderFilter
            value={providerFilter}
            onChange={onProviderFilterChange}
          />

          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                variant="ghost"
                size="icon"
                className="size-7"
                aria-label={t("sessionManager.settingsTitle")}
                onClick={onOpenSettings}
              >
                <Settings2 className="size-3.5" />
              </Button>
            </TooltipTrigger>
            <TooltipContent>{t("sessionManager.settingsTitle")}</TooltipContent>
          </Tooltip>

          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                aria-label={t("common.refresh")}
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

          <SessionTrashButton />
        </div>
      </div>
      {selectionMode && (
        <SessionBatchBar
          selection={selection}
          onBatchDelete={onBatchDelete}
          isDeleting={isDeleting}
          isBatchDeleting={isBatchDeleting}
        />
      )}
    </div>
  );
}
