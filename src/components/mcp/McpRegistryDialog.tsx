import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ExternalLink, Plus, RefreshCw } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { settingsApi } from "@/lib/api";
import {
  mcpRegistryApi,
  type McpRegistryEntry,
  type McpRegistryInfo,
} from "@/lib/api/mcpRegistry";

export const mcpRegistryKey = ["mcp", "registry"] as const;

interface McpRegistryDialogProps {
  existingIds: string[];
  onAdd: (entry: McpRegistryEntry) => void;
  onClose: () => void;
}

function commandLine(entry: McpRegistryEntry): string {
  const spec = entry.server as {
    command?: string;
    args?: string[];
    url?: string;
  };
  if (spec.url) return spec.url;
  return [spec.command, ...(spec.args ?? [])].filter(Boolean).join(" ");
}

/**
 * PL-12: browse the MCP registry. "Add" only opens the normal form with the
 * entry filled in (no app enabled); nothing is installed or started here.
 */
export function McpRegistryDialog({
  existingIds,
  onAdd,
  onClose,
}: McpRegistryDialogProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [query, setQuery] = useState("");
  const [refreshing, setRefreshing] = useState(false);
  const { data, isLoading } = useQuery({
    queryKey: mcpRegistryKey,
    queryFn: () => mcpRegistryApi.get(false),
  });

  const refresh = async () => {
    setRefreshing(true);
    try {
      const next: McpRegistryInfo = await mcpRegistryApi.get(true);
      queryClient.setQueryData(mcpRegistryKey, next);
    } finally {
      setRefreshing(false);
    }
  };

  const entries = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = data?.servers ?? [];
    if (!q) return list;
    return list.filter((e) =>
      [e.id, e.name, e.description, ...e.tags]
        .join(" ")
        .toLowerCase()
        .includes(q),
    );
  }, [data, query]);

  return (
    <Dialog open onOpenChange={(next) => !next && onClose()}>
      <DialogContent className="max-w-3xl">
        <DialogHeader>
          <DialogTitle>{t("mcp.registry.title")}</DialogTitle>
          <DialogDescription>{t("mcp.registry.description")}</DialogDescription>
        </DialogHeader>
        <div className="space-y-3 px-6 py-4">
          <div className="flex items-center gap-2">
            <Input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t("mcp.registry.search")}
              aria-label={t("mcp.registry.search")}
            />
            <Button
              variant="outline"
              size="sm"
              onClick={refresh}
              disabled={refreshing || !data?.url}
              title={data?.url ? undefined : t("mcp.registry.noUrl")}
            >
              <RefreshCw
                size={14}
                className={refreshing ? "mr-1 animate-spin" : "mr-1"}
              />
              {t("mcp.registry.refresh")}
            </Button>
          </div>
          {data && (
            <p
              className="text-xs text-muted-foreground"
              data-testid="mcp-registry-source"
            >
              {t(`mcp.registry.source.${data.source}`)}
              {data.error ? ` · ${t("mcp.registry.offline")}` : ""}
            </p>
          )}
          <ul className="max-h-[50vh] space-y-2 overflow-y-auto">
            {isLoading && (
              <li className="text-sm text-muted-foreground">
                {t("mcp.loading")}
              </li>
            )}
            {entries.map((entry) => {
              const added = existingIds.includes(entry.id);
              return (
                <li
                  key={entry.id}
                  className="flex items-start gap-3 rounded-lg border border-border-default p-3"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                      <span className="text-sm font-medium">{entry.name}</span>
                      {entry.homepage && (
                        <button
                          type="button"
                          className="text-muted-foreground/60 hover:text-foreground"
                          onClick={() =>
                            void settingsApi.openExternal(entry.homepage ?? "")
                          }
                          aria-label={t("mcp.presets.docs")}
                          title={t("mcp.presets.docs")}
                        >
                          <ExternalLink size={12} />
                        </button>
                      )}
                    </div>
                    {entry.description && (
                      <p className="text-xs text-muted-foreground">
                        {entry.description}
                      </p>
                    )}
                    <code className="mt-1 block truncate text-[11px] text-muted-foreground">
                      {commandLine(entry)}
                    </code>
                  </div>
                  <Button
                    size="sm"
                    variant={added ? "ghost" : "outline"}
                    disabled={added}
                    onClick={() => onAdd(entry)}
                    aria-label={t("mcp.registry.addNamed", {
                      name: entry.name,
                    })}
                  >
                    {added ? (
                      t("mcp.registry.added")
                    ) : (
                      <>
                        <Plus size={14} className="mr-1" />
                        {t("mcp.registry.add")}
                      </>
                    )}
                  </Button>
                </li>
              );
            })}
          </ul>
        </div>
      </DialogContent>
    </Dialog>
  );
}
