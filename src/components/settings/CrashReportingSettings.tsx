import { useEffect, useState } from "react";
import { Bug } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { crashReportApi } from "@/lib/api/crashReport";
import { useSaveSettingsMutation } from "@/lib/query/mutations";
import { useSettingsQuery } from "@/lib/query/queries";
import { toast } from "@/lib/toast";

/**
 * SR-04: crash reporting. Upload is off by default and only goes to an
 * endpoint the user configures; the exact payload is shown before sending.
 * "Copy diagnostics" works without uploading anything.
 */
export function CrashReportingSettings() {
  const { t } = useTranslation();
  const { data: settings } = useSettingsQuery();
  const save = useSaveSettingsMutation();
  const [endpoint, setEndpoint] = useState("");
  const [payload, setPayload] = useState<string | null>(null);
  const [crashCount, setCrashCount] = useState(0);
  const [sending, setSending] = useState(false);

  useEffect(
    () => setEndpoint(settings?.crashReportEndpoint ?? ""),
    [settings?.crashReportEndpoint],
  );

  if (!settings) return null;
  const enabled = settings.crashReportUpload === true;
  const savedEndpoint = (settings.crashReportEndpoint ?? "").trim();

  const errorText = (e: unknown) =>
    e instanceof Error ? e.message : String(e);

  const preview = async () => {
    try {
      const p = await crashReportApi.preview();
      setPayload(p.payload);
      setCrashCount(p.crashCount);
    } catch (e) {
      toast.error(errorText(e));
    }
  };

  const send = async () => {
    if (payload === null) return;
    setSending(true);
    try {
      await crashReportApi.send(payload);
      toast.success(t("settings.crashReporting.sent"));
    } catch (e) {
      toast.error(
        t("settings.crashReporting.sendFailed", { error: errorText(e) }),
      );
    } finally {
      setSending(false);
    }
  };

  const copyDiagnostics = async () => {
    try {
      const text = await crashReportApi.diagnostics();
      await navigator.clipboard.writeText(text);
      toast.success(t("settings.crashReporting.copied"));
    } catch (e) {
      toast.error(errorText(e));
    }
  };

  return (
    <section className="mt-6 space-y-3 rounded-lg border border-border/60 p-4">
      <div className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <Bug className="size-4 text-rose-500" />
          <h4 className="text-sm font-medium">
            {t("settings.crashReporting.title")}
          </h4>
        </div>
        <Button
          size="sm"
          variant="outline"
          onClick={() => void copyDiagnostics()}
        >
          {t("settings.crashReporting.copyDiagnostics")}
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.crashReporting.description")}
      </p>
      <label className="flex items-center justify-between gap-3 text-sm">
        {t("settings.crashReporting.upload")}
        <Switch
          aria-label={t("settings.crashReporting.upload")}
          checked={enabled}
          disabled={save.isPending}
          onCheckedChange={(checked) =>
            save.mutate({ ...settings, crashReportUpload: checked })
          }
        />
      </label>
      {enabled && (
        <div className="flex gap-2">
          <Input
            aria-label={t("settings.crashReporting.endpoint")}
            placeholder="https://crash.example.com/report"
            value={endpoint}
            onChange={(e) => setEndpoint(e.target.value)}
          />
          <Button
            size="sm"
            variant="outline"
            disabled={endpoint.trim() === savedEndpoint || save.isPending}
            onClick={() =>
              save.mutate({
                ...settings,
                crashReportEndpoint: endpoint.trim(),
              })
            }
          >
            {t("common.save")}
          </Button>
        </div>
      )}
      <div className="flex gap-2">
        <Button size="sm" variant="outline" onClick={() => void preview()}>
          {t("settings.crashReporting.preview")}
        </Button>
        <Button
          size="sm"
          disabled={!enabled || !savedEndpoint || payload === null || sending}
          onClick={() => void send()}
        >
          {t("settings.crashReporting.send")}
        </Button>
      </div>
      {payload !== null && (
        <div className="space-y-1">
          <p className="text-xs text-muted-foreground">
            {t("settings.crashReporting.previewHint", { count: crashCount })}
          </p>
          <pre
            className="max-h-64 overflow-auto rounded bg-muted p-2 text-xs"
            data-testid="crash-report-payload"
          >
            {payload}
          </pre>
        </div>
      )}
    </section>
  );
}
