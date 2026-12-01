import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Route } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { toast } from "@/lib/toast";
import { passthroughApi, passthroughKey } from "@/lib/api/passthrough";

/**
 * CA-18: route a declarative app's current provider through the local proxy
 * (usage, budgets and the inspector apply; the base URL is restored when
 * the proxy stops).
 */
export function DeclarativeProxyToggle({ appId }: { appId: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settings } = useQuery({
    queryKey: passthroughKey(appId),
    queryFn: () => passthroughApi.get(appId),
  });

  const toggle = async (enabled: boolean) => {
    try {
      const next = await passthroughApi.setDeclarative(appId, enabled);
      queryClient.setQueryData(passthroughKey(appId), next);
      await queryClient.invalidateQueries({ queryKey: ["proxyStatus"] });
    } catch (e) {
      toast.error(t("passthrough.saveFailed"), { description: String(e) });
    }
  };

  const id = `declarative-proxy-${appId}`;
  return (
    <div className="flex items-start justify-between gap-3 rounded-lg border border-border-default px-3 py-2">
      <div className="space-y-0.5">
        <label
          htmlFor={id}
          className="flex items-center gap-1.5 text-sm font-medium"
        >
          <Route className="h-4 w-4" aria-hidden="true" />
          {t("passthrough.declarativeTitle")}
        </label>
        <p className="text-xs text-muted-foreground">
          {t("passthrough.declarativeDescription")}
        </p>
      </div>
      <Switch
        id={id}
        checked={settings?.takeover ?? false}
        onCheckedChange={(on) => void toggle(on)}
      />
    </div>
  );
}
