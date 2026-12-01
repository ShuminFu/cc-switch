import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ExternalLink, Loader2, Search } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { mcpApi } from "@/lib/api/mcp";
import { settingsApi } from "@/lib/api";
import type {
  McpRegistryEntry,
  McpRegistryInstallOption,
} from "@/lib/api/bindings/mcp";

interface Props {
  onInstall: (
    entry: McpRegistryEntry,
    option: McpRegistryInstallOption,
  ) => void;
  onClose: () => void;
}

/**
 * Search the official MCP Registry and hand an install option to the MCP form
 * (MCP-F3). Nothing is installed here: the form shows the generated spec for
 * review and the user fills in the required values before saving.
 */
export function McpRegistryDialog({ onInstall, onClose }: Props) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [entries, setEntries] = useState<McpRegistryEntry[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const requestId = useRef(0);

  const runSearch = useCallback(async (q: string, after: string | null) => {
    const id = ++requestId.current;
    setLoading(true);
    setError(null);
    try {
      const page = await mcpApi.searchRegistry(q, after ?? undefined);
      if (id !== requestId.current) return;
      setEntries((prev) => (after ? [...prev, ...page.entries] : page.entries));
      setCursor(page.nextCursor ?? null);
    } catch (e) {
      if (id !== requestId.current) return;
      if (!after) setEntries([]);
      setError(String(e));
    } finally {
      if (id === requestId.current) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void runSearch("", null);
  }, [runSearch]);

  const open = (url?: string | null) => {
    if (url) settingsApi.openExternal(url).catch(() => undefined);
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-3xl">
        <DialogHeader>
          <DialogTitle>{t("mcp.registry.title")}</DialogTitle>
          <DialogDescription>{t("mcp.registry.description")}</DialogDescription>
        </DialogHeader>
        <form
          className="flex gap-2 px-6"
          onSubmit={(e) => {
            e.preventDefault();
            void runSearch(query, null);
          }}
        >
          <Input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("mcp.registry.searchPlaceholder")}
            aria-label={t("mcp.registry.searchPlaceholder")}
          />
          <Button type="submit" disabled={loading}>
            <Search className="w-4 h-4 mr-1" />
            {t("mcp.registry.search")}
          </Button>
        </form>

        <div className="max-h-[55vh] overflow-y-auto px-6 pb-4 space-y-3">
          {error && (
            <div
              role="alert"
              className="rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 text-sm"
            >
              <div className="font-medium">{t("mcp.registry.unavailable")}</div>
              <div className="text-muted-foreground">
                {t("mcp.registry.useBuiltIn")}
              </div>
              <div className="mt-1 text-xs text-muted-foreground break-all">
                {error}
              </div>
            </div>
          )}
          {!error && !loading && entries.length === 0 && (
            <div className="py-8 text-center text-sm text-muted-foreground">
              {t("mcp.registry.noResults")}
            </div>
          )}
          {entries.map((entry) => (
            <div
              key={entry.name}
              data-testid="mcp-registry-entry"
              className="rounded-lg border border-border-default p-3"
            >
              <div className="flex items-center gap-2">
                <span className="font-medium text-sm">
                  {entry.title || entry.suggestedId}
                </span>
                {entry.version && (
                  <span className="text-xs text-muted-foreground">
                    v{entry.version}
                  </span>
                )}
                {(entry.websiteUrl || entry.repositoryUrl) && (
                  <button
                    type="button"
                    className="text-muted-foreground/60 hover:text-foreground"
                    title={t("mcp.presets.docs")}
                    onClick={() =>
                      open(entry.websiteUrl || entry.repositoryUrl)
                    }
                  >
                    <ExternalLink size={12} />
                  </button>
                )}
              </div>
              <div className="text-xs text-muted-foreground font-mono">
                {entry.name}
              </div>
              {entry.description && (
                <p className="mt-1 text-sm text-muted-foreground">
                  {entry.description}
                </p>
              )}
              <div className="mt-2 space-y-1.5">
                {entry.options.map((option, i) => (
                  <OptionRow
                    key={`${option.source}-${option.label}-${i}`}
                    option={option}
                    onInstall={() => onInstall(entry, option)}
                  />
                ))}
              </div>
            </div>
          ))}
          {loading && (
            <div className="flex justify-center py-4">
              <Loader2 className="w-5 h-5 animate-spin text-muted-foreground" />
            </div>
          )}
          {!loading && cursor && !error && (
            <div className="flex justify-center">
              <Button
                variant="outline"
                size="sm"
                onClick={() => void runSearch(query, cursor)}
              >
                {t("mcp.registry.loadMore")}
              </Button>
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}

function OptionRow({
  option,
  onInstall,
}: {
  option: McpRegistryInstallOption;
  onInstall: () => void;
}) {
  const { t } = useTranslation();
  const vars = [...option.env, ...option.headers];
  const required = vars.filter((v) => v.required);
  return (
    <div className="flex items-start gap-2 rounded-md bg-muted/40 px-2 py-1.5">
      <div className="flex-1 min-w-0 text-xs">
        <div className="flex items-center gap-1.5">
          <span className="rounded bg-muted px-1.5 py-0.5 uppercase">
            {option.transport}
          </span>
          <span className="text-muted-foreground">{option.source}</span>
          <span className="font-mono truncate" title={option.label}>
            {option.label}
          </span>
        </div>
        {required.length > 0 && (
          <div className="mt-1 text-muted-foreground">
            {t("mcp.registry.requires")}{" "}
            {required.map((v, i) => (
              <span key={v.name} title={v.description ?? undefined}>
                {i > 0 ? ", " : ""}
                <span className="font-mono">{v.name}</span>
                {v.secret ? ` (${t("mcp.registry.secret")})` : ""}
              </span>
            ))}
          </div>
        )}
      </div>
      {option.spec ? (
        <Button size="sm" variant="secondary" onClick={onInstall}>
          {t("mcp.registry.install")}
        </Button>
      ) : (
        <span className="text-xs text-muted-foreground">
          {t("mcp.registry.manualOnly")}
        </span>
      )}
    </div>
  );
}
