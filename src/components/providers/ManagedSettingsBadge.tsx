/**
 * "Managed by your organisation" badge (CCS-719): shown on a provider card
 * when a system-wide managed settings file (Claude Code
 * `managed-settings.json`, Codex `managed_config.toml`, Gemini CLI system
 * settings) overrides keys this provider writes. The tooltip lists the
 * overridden keys and the policy files.
 */
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Building2 } from "lucide-react";
import { managedSettingsApi } from "@/lib/api/managedSettings";
import { queryKeys } from "@/lib/query/keys";

const MANAGED_APPS = new Set(["claude", "codex", "gemini"]);

export function useManagedSettingsOverview(appId: string) {
  return useQuery({
    queryKey: queryKeys.managedSettings(appId),
    queryFn: () => managedSettingsApi.overview(appId),
    enabled: MANAGED_APPS.has(appId),
    staleTime: 60_000,
  });
}

interface ManagedSettingsBadgeProps {
  appId: string;
  providerId: string;
}

export function ManagedSettingsBadge({
  appId,
  providerId,
}: ManagedSettingsBadgeProps) {
  const { t } = useTranslation();
  const { data } = useManagedSettingsOverview(appId);
  const keys = data?.providerOverrides[providerId];
  if (!data || !keys || keys.length === 0) return null;
  const title = t("managedSettings.badgeTooltip", {
    keys: keys.join(", "),
    paths: data.sources.map((s) => s.path).join(", "),
  });
  return (
    <span
      className="inline-flex items-center gap-1 rounded-md bg-amber-100 px-1.5 py-0.5 text-[10px] font-semibold text-amber-800 dark:bg-amber-900/40 dark:text-amber-200"
      title={title}
      aria-label={title}
      data-testid="managed-settings-badge"
    >
      <Building2 className="h-3 w-3" aria-hidden="true" />
      {t("managedSettings.badge")}
    </span>
  );
}
