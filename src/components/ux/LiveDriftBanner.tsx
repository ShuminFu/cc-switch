import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { FileWarning } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  LIVE_CONFIG_DRIFT_EVENT,
  uxApi,
  type DriftAction,
  type LiveDrift,
} from "@/lib/api";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Pending live-config drifts: initial fetch + `live-config-drift` events. */
export function useLiveDrift() {
  const [drifts, setDrifts] = useState<LiveDrift[]>([]);

  useEffect(() => {
    let cancelled = false;
    uxApi
      .getLiveConfigDrift()
      .then((list) => {
        if (!cancelled && Array.isArray(list)) setDrifts(list);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);

  useTauriEvent<LiveDrift>(LIVE_CONFIG_DRIFT_EVENT, (drift) => {
    setDrifts((prev) => [...prev.filter((d) => d.path !== drift.path), drift]);
  });

  const clearApp = useCallback((app: string) => {
    setDrifts((prev) => prev.filter((d) => d.app !== app));
  }, []);

  return { drifts, clearApp };
}

/**
 * Banner shown when a live config was edited outside CC Switch (UX-08):
 * keep the edit (import it into the current provider) or restore it.
 */
export function LiveDriftBanner() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { drifts, clearApp } = useLiveDrift();
  const [busy, setBusy] = useState<string | null>(null);

  const apps = [...new Set(drifts.map((d) => d.app))];
  if (apps.length === 0) return null;

  const resolve = async (app: string, action: DriftAction) => {
    setBusy(app);
    try {
      await uxApi.resolveLiveConfigDrift(app, action);
      clearApp(app);
      await queryClient.invalidateQueries({ queryKey: ["providers", app] });
      if (action !== "dismiss") {
        toast.success(
          action === "keep" ? t("ux.drift.kept") : t("ux.drift.restored"),
        );
      }
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div
      className="space-y-2 px-6 pt-2"
      role="region"
      aria-label={t("ux.drift.region")}
    >
      {apps.map((app) => {
        const files = drifts.filter((d) => d.app === app);
        return (
          <div
            key={app}
            role="alert"
            className="flex flex-wrap items-center gap-3 rounded-lg border border-amber-500/40 bg-amber-500/10 px-4 py-2 text-sm text-amber-900 dark:text-amber-100"
          >
            <FileWarning className="h-4 w-4 shrink-0" aria-hidden="true" />
            <div className="min-w-0 flex-1">
              <p className="font-medium">
                {t("ux.drift.title", { app: t(`apps.${app}`) })}
              </p>
              <p className="truncate text-xs opacity-80">
                {files.map((f) => f.path).join(", ")}
              </p>
            </div>
            <div className="flex gap-2">
              <Button
                size="sm"
                variant="outline"
                disabled={busy === app}
                onClick={() => void resolve(app, "keep")}
              >
                {t("ux.drift.keepMine")}
              </Button>
              <Button
                size="sm"
                variant="outline"
                disabled={busy === app}
                onClick={() => void resolve(app, "restore")}
              >
                {t("ux.drift.restore")}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy === app}
                onClick={() => void resolve(app, "dismiss")}
              >
                {t("ux.drift.dismiss")}
              </Button>
            </div>
          </div>
        );
      })}
    </div>
  );
}
