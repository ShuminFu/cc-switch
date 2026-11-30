import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Cpu, Plus, RefreshCw } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  LOCAL_MODEL_APPS,
  localModelsApi,
  type LocalServer,
} from "@/lib/api/localModels";
import type { AppId } from "@/lib/api";
import { toast } from "@/lib/toast";

interface LocalModelsPanelProps {
  appId: AppId;
  /** Called after a provider was created (e.g. to close the dialog). */
  onCreated?: () => void;
}

export function supportsLocalModels(appId: AppId): boolean {
  return (LOCAL_MODEL_APPS as readonly string[]).includes(appId);
}

function ServerRow({
  server,
  appId,
  onCreated,
}: {
  server: LocalServer;
  appId: AppId;
  onCreated?: () => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [model, setModel] = useState(server.models[0] ?? "");
  const add = useMutation({
    mutationFn: () =>
      localModelsApi.addProvider(appId, server.runtime, server.baseUrl, model),
    onSuccess: async (provider) => {
      await queryClient.invalidateQueries({ queryKey: ["providers", appId] });
      toast.success(t("localModels.added", { name: provider.name }));
      onCreated?.();
    },
    onError: (error) => toast.error(t("localModels.addFailed"), { error }),
  });

  return (
    <li className="flex flex-wrap items-center gap-2 text-sm">
      <span className="font-medium">{server.label}</span>
      <span className="text-xs text-muted-foreground">
        {server.baseUrl} · {server.latencyMs} ms
      </span>
      {server.models.length === 0 ? (
        <span className="text-xs text-muted-foreground">
          {t("localModels.noModels")}
        </span>
      ) : (
        <>
          <select
            aria-label={t("localModels.model", { server: server.label })}
            className="ml-auto h-8 max-w-[14rem] rounded-md border border-border-default bg-background px-2 text-sm"
            value={model}
            onChange={(e) => setModel(e.target.value)}
          >
            {server.models.map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </select>
          <Button
            type="button"
            size="sm"
            disabled={!model || add.isPending}
            onClick={() => add.mutate()}
          >
            <Plus className="mr-1 h-3.5 w-3.5" />
            {t("localModels.add")}
          </Button>
        </>
      )}
    </li>
  );
}

/**
 * PL-07: running Ollama / LM Studio / llama.cpp servers, with one-click
 * provider creation. Detection only runs while this panel is shown.
 */
export function LocalModelsPanel({ appId, onCreated }: LocalModelsPanelProps) {
  const { t } = useTranslation();
  const { data, isFetching, refetch } = useQuery({
    queryKey: ["localModels"],
    queryFn: localModelsApi.discover,
    staleTime: 10_000,
    enabled: supportsLocalModels(appId),
  });

  if (!supportsLocalModels(appId)) return null;
  const servers = data ?? [];

  return (
    <section
      className="mb-4 space-y-2 rounded-lg border border-border/60 p-3"
      data-testid="local-models-panel"
    >
      <div className="flex items-center gap-2">
        <Cpu className="size-4 text-emerald-500" />
        <h4 className="text-sm font-medium">{t("localModels.title")}</h4>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className="ml-auto h-7 px-2"
          aria-label={t("localModels.refresh")}
          disabled={isFetching}
          onClick={() => void refetch()}
        >
          <RefreshCw
            className={`h-3.5 w-3.5 ${isFetching ? "animate-spin" : ""}`}
          />
        </Button>
      </div>
      {servers.length === 0 ? (
        <p className="text-xs text-muted-foreground">
          {isFetching ? t("localModels.detecting") : t("localModels.none")}
        </p>
      ) : (
        <>
          <ul className="space-y-2">
            {servers.map((s) => (
              <ServerRow
                key={`${s.runtime}-${s.baseUrl}`}
                server={s}
                appId={appId}
                onCreated={onCreated}
              />
            ))}
          </ul>
          {appId === "claude" && (
            <p className="text-xs text-muted-foreground">
              {t("localModels.claudeProxyHint")}
            </p>
          )}
        </>
      )}
    </section>
  );
}
