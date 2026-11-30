import { useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Search, X } from "lucide-react";
import { Input } from "@/components/ui/input";
import {
  searchSettings,
  type SettingEntry,
  type SettingSearchResult,
} from "@/lib/settingsRegistry";
import { cn } from "@/lib/utils";

const MAX_RESULTS = 12;

/**
 * UX-16: search box over every setting (labels and descriptions in the
 * current language). Arrow keys move through the results, Enter opens one.
 */
export function SettingsSearch({
  onSelect,
}: {
  onSelect: (entry: SettingEntry) => void;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const listId = useId();
  const results: SettingSearchResult[] = useMemo(
    () => searchSettings(query, (key) => t(key)).slice(0, MAX_RESULTS),
    [query, t],
  );
  const open = query.trim().length > 0;

  const choose = (result: SettingSearchResult | undefined) => {
    if (!result) return;
    onSelect(result.entry);
    setQuery("");
    setActive(0);
  };

  return (
    <div className="relative mb-4">
      <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
      <Input
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setActive(0);
        }}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown") {
            e.preventDefault();
            setActive((i) => Math.min(i + 1, results.length - 1));
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            setActive((i) => Math.max(i - 1, 0));
          } else if (e.key === "Enter") {
            e.preventDefault();
            choose(results[active]);
          } else if (e.key === "Escape" && query) {
            e.preventDefault();
            e.stopPropagation();
            setQuery("");
          }
        }}
        placeholder={t("settings.search.placeholder")}
        aria-label={t("settings.search.placeholder")}
        role="combobox"
        aria-expanded={open}
        aria-controls={listId}
        aria-activedescendant={
          open && results[active] ? `${listId}-${active}` : undefined
        }
        className="pl-9 pr-9"
      />
      {query && (
        <button
          type="button"
          aria-label={t("common.clear")}
          onClick={() => setQuery("")}
          className="absolute right-3 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
        >
          <X className="size-4" />
        </button>
      )}
      {open && (
        <ul
          id={listId}
          role="listbox"
          aria-label={t("settings.search.results")}
          className="absolute z-50 mt-1 max-h-80 w-full overflow-y-auto rounded-lg border border-border bg-popover p-1 shadow-lg"
        >
          {results.length === 0 ? (
            <li className="px-3 py-2 text-sm text-muted-foreground">
              {t("settings.search.noResults")}
            </li>
          ) : (
            results.map((result, i) => (
              <li
                key={result.entry.id}
                id={`${listId}-${i}`}
                role="option"
                aria-selected={i === active}
                onMouseEnter={() => setActive(i)}
                onMouseDown={(e) => {
                  e.preventDefault();
                  choose(result);
                }}
                className={cn(
                  "cursor-pointer rounded-md px-3 py-2",
                  i === active && "bg-muted",
                )}
              >
                <div className="text-sm font-medium text-foreground">
                  {result.label}
                </div>
                <div className="text-xs text-muted-foreground">
                  {result.path}
                </div>
              </li>
            ))
          )}
        </ul>
      )}
    </div>
  );
}
