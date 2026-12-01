/** Signer keys trusted for team-bundle import (CCS-723). */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { teamBundlesApi } from "@/lib/api/teamBundles";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { queryKeys } from "@/lib/query/keys";
import { trustedKeysOptions } from "@/lib/query/teamBundles";

export function TrustedKeysList() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const trusted = useQuery(trustedKeysOptions());
  const removeTrusted = useAppMutation({
    mutationFn: (keyId: string) => teamBundlesApi.removeTrustedKey(keyId),
    onSuccess: () =>
      queryClient.invalidateQueries({
        queryKey: queryKeys.teamBundles.trustedKeys,
      }),
  });

  const keys = trusted.data ?? [];
  if (keys.length === 0) return null;
  return (
    <div className="space-y-1">
      <p className="text-xs font-medium">{t("teamBundles.trustedKeys")}</p>
      {keys.map((entry) => (
        <div
          key={entry.keyId}
          className="flex items-center justify-between rounded border border-border px-2 py-1 font-mono text-xs"
        >
          {entry.keyId}
          <Button
            size="icon"
            variant="ghost"
            className="h-6 w-6"
            aria-label={t("teamBundles.untrust")}
            onClick={() => removeTrusted.mutate(entry.keyId)}
          >
            <Trash2 className="h-3.5 w-3.5" />
          </Button>
        </div>
      ))}
    </div>
  );
}
