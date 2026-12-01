import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Save } from "lucide-react";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import {
  proxyToolsApi,
  type OtelSettings,
  type OtelUpdate,
} from "@/lib/api/proxyTools";
import { extractErrorMessage } from "@/utils/errorUtils";

const otelKey = ["proxyTools", "otel"] as const;

/** OB-08: opt-in OpenTelemetry (OTLP/HTTP) export of proxy traces. */
export function OtelSettingsSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data } = useQuery({
    queryKey: otelKey,
    queryFn: () => proxyToolsApi.getOtelSettings(),
  });
  const [draft, setDraft] = useState<OtelSettings>({
    enabled: false,
    endpoint: "",
    serviceName: "cc-switch",
    hasToken: false,
  });
  const [token, setToken] = useState("");
  useEffect(() => {
    if (data) setDraft(data);
  }, [data]);
  const save = useMutation({
    mutationFn: (update: OtelUpdate) => proxyToolsApi.saveOtelSettings(update),
    onSuccess: (saved) => {
      queryClient.setQueryData(otelKey, saved);
      setToken("");
      toast.success(t("proxyTools.saved"));
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  const update = (patch: Partial<OtelUpdate>): OtelUpdate => ({
    enabled: draft.enabled,
    endpoint: draft.endpoint,
    serviceName: draft.serviceName,
    ...patch,
  });

  return (
    <section
      className="space-y-3 rounded-lg border border-border/50 p-4"
      data-setting-id="otelExport"
    >
      <div>
        <h4 className="text-sm font-semibold">{t("proxyTools.otel.title")}</h4>
        <p className="text-xs text-muted-foreground">
          {t("proxyTools.otel.description")}
        </p>
      </div>
      <label className="flex items-center gap-2 text-sm">
        <Switch
          checked={draft.enabled}
          aria-label={t("proxyTools.otel.enabled")}
          disabled={save.isPending || draft.endpoint.trim() === ""}
          onCheckedChange={(enabled) => save.mutate(update({ enabled }))}
        />
        {t("proxyTools.otel.enabled")}
      </label>
      <div className="grid gap-2 sm:grid-cols-2">
        <Input
          aria-label={t("proxyTools.otel.endpoint")}
          placeholder="http://localhost:4318"
          value={draft.endpoint}
          onChange={(e) => setDraft({ ...draft, endpoint: e.target.value })}
        />
        <Input
          aria-label={t("proxyTools.otel.serviceName")}
          placeholder="cc-switch"
          value={draft.serviceName}
          onChange={(e) => setDraft({ ...draft, serviceName: e.target.value })}
        />
        <Input
          type="password"
          aria-label={t("proxyTools.otel.token")}
          placeholder={
            draft.hasToken
              ? t("proxyTools.otel.tokenSet")
              : t("proxyTools.otel.tokenPlaceholder")
          }
          value={token}
          onChange={(e) => setToken(e.target.value)}
        />
        <div className="flex items-center gap-2">
          <Button
            size="sm"
            disabled={save.isPending}
            onClick={() =>
              save.mutate(
                update(token.trim() !== "" ? { token: token.trim() } : {}),
              )
            }
          >
            <Save className="mr-1 h-4 w-4" />
            {t("common.save")}
          </Button>
          {draft.hasToken && (
            <Button
              size="sm"
              variant="ghost"
              disabled={save.isPending}
              onClick={() => save.mutate(update({ token: "" }))}
            >
              {t("proxyTools.otel.removeToken")}
            </Button>
          )}
        </div>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("proxyTools.otel.privacy")}
      </p>
    </section>
  );
}
