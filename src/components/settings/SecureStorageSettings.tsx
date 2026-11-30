import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { KeyRound, TriangleAlert } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Switch } from "@/components/ui/switch";
import { secureStorageApi } from "@/lib/api/secureStorage";

const KEY = ["secureStorage"] as const;

/** FEAT-06: keep API keys and passwords in the OS keychain. */
export function SecureStorageSettings() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: status } = useQuery({
    queryKey: KEY,
    queryFn: secureStorageApi.status,
  });
  const toggle = useMutation({
    mutationFn: secureStorageApi.setEnabled,
    onSuccess: (next) => queryClient.setQueryData(KEY, next),
    meta: { toastOnError: true },
  });

  if (!status) return null;
  const active = status.enabled && status.available;

  return (
    <section
      className="mt-6 space-y-2 rounded-lg border border-border/60 p-4"
      data-setting-id="secureStorage"
    >
      <div className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <KeyRound className="size-4 text-emerald-500" />
          <h4 className="text-sm font-medium">
            {t("settings.secureStorage.title")}
          </h4>
        </div>
        <Switch
          aria-label={t("settings.secureStorage.title")}
          checked={active}
          disabled={!status.available || toggle.isPending}
          onCheckedChange={(checked) => toggle.mutate(checked)}
        />
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.secureStorage.description")}
      </p>
      {!status.available && (
        <p
          className="flex items-start gap-1.5 text-xs text-amber-600 dark:text-amber-400"
          data-testid="secure-storage-unavailable"
        >
          <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
          {/* PL-09: portable mode keeps secrets beside the executable. */}
          {status.reason === "portable"
            ? t("settings.secureStorage.portable")
            : t("settings.secureStorage.unavailable", {
                reason: status.reason ?? "",
              })}
        </p>
      )}
    </section>
  );
}
