import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import {
  CheckCircle2,
  Download,
  Edit3,
  ExternalLink,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { cn } from "@/lib/utils";
import { toast } from "@/lib/toast";
import { settingsApi } from "@/lib/api";
import { useAllMcpServers } from "@/hooks/useMcp";
import {
  declarativeAppsApi,
  declarativeAppsKey,
  type DeclarativeAppInfo,
  type DeclarativeAppState,
  type DeclarativeProvider,
} from "@/lib/api/declarativeApps";
import { DeclarativeProviderForm } from "./DeclarativeProviderForm";
import { DeclarativeProxyToggle } from "./DeclarativeProxyToggle";
import { DeclarativeExtras } from "./DeclarativeExtras";

/** One declarative app: its files, providers and MCP selection (PL-06). */
export function DeclarativeAppCard({ app }: { app: DeclarativeAppInfo }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { spec, state } = app;
  const [editing, setEditing] = useState<DeclarativeProvider | "new" | null>(
    null,
  );
  const { data: mcpServers } = useAllMcpServers();

  const setState = (next: DeclarativeAppState) =>
    queryClient.setQueryData<DeclarativeAppInfo[]>(declarativeAppsKey, (prev) =>
      prev?.map((a) => (a.spec.id === spec.id ? { ...a, state: next } : a)),
    );

  const run = async (
    action: () => Promise<DeclarativeAppState>,
    successKey: string,
  ) => {
    try {
      setState(await action());
      toast.success(t(successKey), { closeButton: true });
    } catch (e) {
      toast.error(t("common.error"), { description: String(e) });
    }
  };

  const save = async (provider: DeclarativeProvider) => {
    await run(
      () => declarativeAppsApi.saveProvider(spec.id, provider),
      "moreApps.saved",
    );
    setEditing(null);
  };

  const toggleMcp = (id: string, on: boolean) => {
    const next = on
      ? [...state.mcpServers, id]
      : state.mcpServers.filter((s) => s !== id);
    void run(
      () => declarativeAppsApi.setMcpServers(spec.id, next),
      "moreApps.mcp.synced",
    );
  };

  const importMcp = async () => {
    try {
      const count = await declarativeAppsApi.importMcp(spec.id);
      await queryClient.invalidateQueries({ queryKey: ["mcp", "all"] });
      toast.success(t("moreApps.mcp.imported", { count }));
    } catch (e) {
      toast.error(t("common.error"), { description: String(e) });
    }
  };

  return (
    <section
      className="space-y-4 rounded-xl border border-border-default p-4"
      aria-labelledby={`app-${spec.id}`}
    >
      <header className="flex items-start justify-between gap-3">
        <div>
          <div className="flex items-center gap-2">
            <h3 id={`app-${spec.id}`} className="text-base font-semibold">
              {spec.name}
            </h3>
            <span className="rounded bg-muted px-1.5 py-0.5 text-[10px] text-muted-foreground">
              {t(
                app.source === "plugin"
                  ? "moreApps.sourcePlugin"
                  : "moreApps.sourceBuiltin",
              )}
            </span>
            {spec.homepage && (
              <button
                type="button"
                className="text-muted-foreground/60 hover:text-foreground"
                onClick={() =>
                  void settingsApi.openExternal(spec.homepage ?? "")
                }
                aria-label={t("moreApps.homepage")}
                title={t("moreApps.homepage")}
              >
                <ExternalLink size={12} />
              </button>
            )}
          </div>
          <ul className="mt-1 space-y-0.5 text-[11px] text-muted-foreground">
            {app.paths.map((p) => (
              <li key={p.id}>
                <code>{p.path}</code>
                {!p.exists && ` · ${t("moreApps.fileMissing")}`}
              </li>
            ))}
          </ul>
        </div>
        {editing === null && (
          <Button size="sm" variant="outline" onClick={() => setEditing("new")}>
            {t("moreApps.addProvider")}
          </Button>
        )}
      </header>

      {editing !== null && (
        <DeclarativeProviderForm
          spec={spec}
          initial={editing === "new" ? undefined : editing}
          onSave={save}
          onCancel={() => setEditing(null)}
        />
      )}

      <div>
        <h4 className="mb-1 text-sm font-medium">{t("moreApps.providers")}</h4>
        {state.providers.length === 0 ? (
          <p className="text-xs text-muted-foreground">
            {t("moreApps.noProviders")}
          </p>
        ) : (
          <ul className="divide-y divide-border-default rounded-lg border border-border-default">
            {state.providers.map((p) => {
              const current = state.current === p.id;
              return (
                <li
                  key={p.id}
                  className={cn(
                    "flex items-center gap-2 px-3 py-2",
                    current && "bg-emerald-500/5",
                  )}
                >
                  <div className="min-w-0 flex-1">
                    <div className="text-sm">{p.name}</div>
                    <div className="truncate text-[11px] text-muted-foreground">
                      {[p.values.baseUrl, p.values.model]
                        .filter(Boolean)
                        .join(" · ")}
                    </div>
                  </div>
                  {current ? (
                    <span className="flex items-center gap-1 text-xs text-emerald-600 dark:text-emerald-400">
                      <CheckCircle2 size={14} />
                      {t("moreApps.current")}
                    </span>
                  ) : (
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() =>
                        void run(
                          () =>
                            declarativeAppsApi.switchProvider(spec.id, p.id),
                          "moreApps.switched",
                        )
                      }
                    >
                      {t("moreApps.use")}
                    </Button>
                  )}
                  <Button
                    size="icon"
                    variant="ghost"
                    className="h-7 w-7"
                    onClick={() => setEditing(p)}
                    aria-label={t("common.edit")}
                  >
                    <Edit3 size={14} />
                  </Button>
                  <Button
                    size="icon"
                    variant="ghost"
                    className="h-7 w-7"
                    disabled={current}
                    onClick={() =>
                      void run(
                        () => declarativeAppsApi.deleteProvider(spec.id, p.id),
                        "moreApps.deleted",
                      )
                    }
                    aria-label={t("common.delete")}
                  >
                    <Trash2 size={14} />
                  </Button>
                </li>
              );
            })}
          </ul>
        )}
      </div>

      {spec.proxy && <DeclarativeProxyToggle appId={spec.id} />}

      <DeclarativeExtras app={app} run={run} />

      {spec.mcp && (
        <div>
          <div className="mb-1 flex items-center justify-between">
            <h4 className="text-sm font-medium">{t("moreApps.mcp.title")}</h4>
            <Button size="sm" variant="ghost" onClick={importMcp}>
              <Download size={14} className="mr-1" />
              {t("moreApps.mcp.import")}
            </Button>
          </div>
          <p className="mb-2 text-xs text-muted-foreground">
            {t("moreApps.mcp.description")}
          </p>
          {!mcpServers || Object.keys(mcpServers).length === 0 ? (
            <p className="text-xs text-muted-foreground">
              {t("moreApps.mcp.none")}
            </p>
          ) : (
            <div className="flex flex-wrap gap-x-4 gap-y-2">
              {Object.values(mcpServers).map((server) => (
                <label
                  key={server.id}
                  className="flex items-center gap-1.5 text-xs"
                >
                  <Checkbox
                    checked={state.mcpServers.includes(server.id)}
                    onCheckedChange={(v) => toggleMcp(server.id, v === true)}
                  />
                  {server.name || server.id}
                </label>
              ))}
            </div>
          )}
        </div>
      )}
    </section>
  );
}
