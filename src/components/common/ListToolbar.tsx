import type { ReactNode, Ref } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, Search, X } from "lucide-react";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import type { AppId } from "@/lib/api/types";
import { APP_ICON_MAP } from "@/config/appConfig";
import type { ListSelection } from "@/hooks/useListSelection";

interface ListToolbarProps {
  query: string;
  onQueryChange: (query: string) => void;
  placeholder: string;
  /** Accessible name of the search box. */
  searchLabel: string;
  /** Present for lists with bulk actions. */
  selection?: ListSelection;
  /** Shown while at least one row is selected. */
  bulkActions?: ReactNode;
  /** Lets a list focus its search box (e.g. on Ctrl/Cmd+F). */
  inputRef?: Ref<HTMLInputElement>;
  /** Extra hint for the search box, e.g. the shortcut that focuses it. */
  keyShortcuts?: string;
}

/**
 * UX-07: search + select-all + bulk actions, shared by the provider, MCP,
 * skills and prompt lists.
 */
export function ListToolbar({
  query,
  onQueryChange,
  placeholder,
  searchLabel,
  selection,
  bulkActions,
  inputRef,
  keyShortcuts,
}: ListToolbarProps) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-wrap items-center gap-2 mb-3">
      {selection && (
        <Checkbox
          aria-label={t("list.selectAll")}
          checked={
            selection.allSelected
              ? true
              : selection.someSelected
                ? "indeterminate"
                : false
          }
          onCheckedChange={() => selection.toggleAll()}
        />
      )}
      <div className="relative flex-1 min-w-[10rem]">
        <Search
          className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground"
          aria-hidden="true"
        />
        <Input
          ref={inputRef}
          type="search"
          aria-keyshortcuts={keyShortcuts}
          value={query}
          onChange={(e) => onQueryChange(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape" && query) {
              e.preventDefault();
              e.stopPropagation();
              onQueryChange("");
            }
          }}
          placeholder={placeholder}
          aria-label={searchLabel}
          className="h-8 pl-9"
        />
      </div>
      {selection && selection.count > 0 && (
        <div
          className="flex items-center gap-2"
          role="group"
          aria-label={t("list.bulkActions")}
        >
          <span className="text-xs text-muted-foreground" aria-live="polite">
            {t("list.selectedCount", { count: selection.count })}
          </span>
          {bulkActions}
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="h-7 w-7"
            aria-label={t("list.clearSelection")}
            onClick={selection.clear}
          >
            <X className="h-3.5 w-3.5" />
          </Button>
        </div>
      )}
    </div>
  );
}

/** "Enable in… / Disable in…" menus for lists with per-app toggles. */
export function BulkAppToggleMenu({
  appIds,
  onApply,
  disabled,
}: {
  appIds: readonly AppId[];
  onApply: (app: AppId, enabled: boolean) => void;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <>
      {([true, false] as const).map((enabled) => (
        <DropdownMenu key={String(enabled)}>
          <DropdownMenuTrigger asChild>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-7 gap-1 text-xs"
              disabled={disabled}
            >
              {enabled ? t("list.enableIn") : t("list.disableIn")}
              <ChevronDown className="h-3 w-3" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            {appIds.map((app) => (
              <DropdownMenuItem
                key={app}
                onSelect={() => onApply(app, enabled)}
              >
                {APP_ICON_MAP[app].label}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      ))}
    </>
  );
}
