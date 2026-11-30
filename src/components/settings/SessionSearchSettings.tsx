import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { TextSearch } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Switch } from "@/components/ui/switch";
import { sessionsApi } from "@/lib/api/sessions";
import { sessionSearchStatusKey } from "@/hooks/useSessionContentSearch";

/** UX-11: turn the session full-text index on or off. */
export function SessionSearchSettings() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: status } = useQuery({
    queryKey: sessionSearchStatusKey,
    queryFn: sessionsApi.searchStatus,
  });
  const toggle = useMutation({
    mutationFn: sessionsApi.setSearchEnabled,
    onSuccess: (next) => queryClient.setQueryData(sessionSearchStatusKey, next),
    meta: { toastOnError: true },
  });

  if (!status) return null;

  return (
    <section
      className="mt-6 space-y-2 rounded-lg border border-border/60 p-4"
      data-setting-id="sessionSearchIndex"
    >
      <div className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <TextSearch className="size-4 text-sky-500" />
          <h4 className="text-sm font-medium">
            {t("settings.sessionSearch.title")}
          </h4>
        </div>
        <Switch
          aria-label={t("settings.sessionSearch.title")}
          checked={status.enabled}
          disabled={toggle.isPending}
          onCheckedChange={(checked) => toggle.mutate(checked)}
        />
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.sessionSearch.description")}
      </p>
      {status.enabled && (
        <p
          className="text-xs text-muted-foreground"
          data-testid="session-search-status"
        >
          {status.indexing
            ? t("settings.sessionSearch.indexing")
            : t("settings.sessionSearch.indexed", {
                count: status.indexedSessions,
              })}
        </p>
      )}
    </section>
  );
}
