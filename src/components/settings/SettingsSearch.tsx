/** Settings search box with its result list (CCS-736). */
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import i18next from "i18next";
import { Search } from "lucide-react";
import { Input } from "@/components/ui/input";
import { loadEnglishLocale } from "@/i18n/englishLocale";
import { searchSettings } from "./settingsIndex";

const SETTINGS_TAB_LABEL_KEYS: Record<string, string> = {
  general: "settings.tabGeneral",
  proxy: "settings.tabProxy",
  auth: "settings.tabAuth",
  advanced: "settings.tabAdvanced",
  usage: "usage.title",
  about: "common.about",
};

export function SettingsSearch({
  onReveal,
}: {
  onReveal: (id: string) => void;
}) {
  const { t } = useTranslation();
  const [searchQuery, setSearchQuery] = useState("");
  // English labels are only loaded on demand (CCS-1101); the store's
  // "added" event re-renders with a new `t`, which re-runs the search.
  const searching = searchQuery.trim() !== "";
  useEffect(() => {
    if (searching && i18next.language !== "en") void loadEnglishLocale();
  }, [searching]);
  const searchResults = useMemo(
    () =>
      searchSettings(
        searchQuery,
        t,
        // English labels also match (e.g. a user following English docs).
        i18next.language === "en" ? undefined : i18next.getFixedT("en"),
      ),
    [searchQuery, t],
  );

  return (
    <div className="relative mb-3" role="search">
      <Search
        className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground"
        aria-hidden="true"
      />
      <Input
        type="search"
        value={searchQuery}
        onChange={(e) => setSearchQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && searchResults[0]) {
            e.preventDefault();
            onReveal(searchResults[0].id);
            setSearchQuery("");
          } else if (e.key === "Escape" && searchQuery) {
            e.preventDefault();
            e.stopPropagation();
            setSearchQuery("");
          }
        }}
        placeholder={t("settings.search.placeholder")}
        aria-label={t("settings.search.placeholder")}
        aria-controls={searching ? "settings-search-results" : undefined}
        className="pl-9"
      />
      {searching && (
        <div
          id="settings-search-results"
          className="absolute left-0 right-0 top-full z-20 mt-1 max-h-72 overflow-y-auto rounded-md border border-border bg-popover p-1 shadow-md"
        >
          {searchResults.length === 0 ? (
            <p className="px-2 py-1.5 text-sm text-muted-foreground">
              {t("settings.search.empty")}
            </p>
          ) : (
            <ul aria-label={t("settings.search.results")}>
              {searchResults.map((entry) => (
                <li key={entry.id}>
                  <button
                    type="button"
                    data-settings-result={entry.id}
                    className="flex w-full items-center justify-between gap-3 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent focus-visible:bg-accent"
                    onClick={() => {
                      onReveal(entry.id);
                      setSearchQuery("");
                    }}
                  >
                    <span>{t(entry.labelKey)}</span>
                    <span className="text-xs text-muted-foreground">
                      {t(SETTINGS_TAB_LABEL_KEYS[entry.tab])}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}
