import { useId, useMemo, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { Search } from "lucide-react";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import {
  SETTINGS_TAB_LABEL_KEYS,
  searchSettings,
  type SettingsSearchEntry,
} from "./settingsSearchIndex";

/**
 * UX-08: search across every settings tab. Picking a result switches to its
 * tab and, for accordion sections, opens and scrolls to the section.
 */
export function SettingsSearch({
  onSelect,
}: {
  onSelect: (entry: SettingsSearchEntry) => void;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const listId = useId();
  const results = useMemo(() => searchSettings(query, t), [query, t]);

  const choose = (entry: SettingsSearchEntry) => {
    setQuery("");
    setActive(0);
    onSelect(entry);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (results.length === 0) {
      if (event.key === "Escape" && query) {
        event.preventDefault();
        event.stopPropagation();
        setQuery("");
      }
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setActive((i) => (i + 1) % results.length);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setActive((i) => (i - 1 + results.length) % results.length);
    } else if (event.key === "Enter") {
      event.preventDefault();
      choose(results[Math.min(active, results.length - 1)]);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      setQuery("");
    }
  };

  const open = query.trim().length > 0;

  return (
    <div className="relative mb-4">
      <Search
        className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground"
        aria-hidden="true"
      />
      <Input
        type="search"
        role="combobox"
        aria-label={t("settings.search.label")}
        aria-expanded={open}
        aria-controls={listId}
        aria-autocomplete="list"
        aria-activedescendant={
          open && results.length > 0 ? `${listId}-${active}` : undefined
        }
        placeholder={t("settings.search.placeholder")}
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setActive(0);
        }}
        onKeyDown={onKeyDown}
        className="pl-9"
      />
      {open && (
        <ul
          id={listId}
          role="listbox"
          aria-label={t("settings.search.label")}
          className="absolute z-20 mt-1 max-h-72 w-full overflow-auto rounded-md border border-border bg-popover p-1 shadow-lg"
        >
          {results.length === 0 ? (
            <li className="px-3 py-2 text-sm text-muted-foreground">
              {t("settings.search.noResults")}
            </li>
          ) : (
            results.map((entry, i) => (
              // Keyboard selection goes through the combobox input
              // (arrows + Enter via aria-activedescendant).
              // eslint-disable-next-line jsx-a11y/click-events-have-key-events
              <li
                key={entry.id}
                id={`${listId}-${i}`}
                role="option"
                aria-selected={i === active}
                className={cn(
                  "flex cursor-pointer items-center justify-between gap-3 rounded-sm px-3 py-2 text-sm",
                  i === active ? "bg-accent text-accent-foreground" : "",
                )}
                onMouseEnter={() => setActive(i)}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => choose(entry)}
              >
                <span>{t(entry.titleKey)}</span>
                <span className="text-xs text-muted-foreground">
                  {t(SETTINGS_TAB_LABEL_KEYS[entry.tab])}
                </span>
              </li>
            ))
          )}
        </ul>
      )}
    </div>
  );
}

/**
 * Bring a section into view after its tab rendered: open it if it is a
 * collapsed accordion item, then scroll to it.
 */
export function revealSettingsSection(id: string) {
  const el = document.querySelector<HTMLElement>(
    `[data-settings-section="${id}"]`,
  );
  if (!el) return;
  if (el.getAttribute("data-state") === "closed") {
    el.querySelector<HTMLButtonElement>(
      "button[aria-expanded='false']",
    )?.click();
  }
  el.scrollIntoView?.({ block: "start", behavior: "smooth" });
}
