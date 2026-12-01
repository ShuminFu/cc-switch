/**
 * Deep-link review of a pack (CCS-735): `ccswitch://v1/import?resource=pack
 * &url=https://…`. The backend downloads and verifies the pack first; only a
 * pack signed by a trusted vendor key is shown with an Install button, and
 * installing uses exactly the reviewed bytes.
 */
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { DialogFooter } from "@/components/ui/dialog";
import { packsApi } from "@/lib/api/packs";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";
import { PackPreviewCard } from "./PackPreviewCard";
import { DowngradeConfirm, installAllowed } from "./DowngradeConfirm";

interface PackImportPanelProps {
  url: string;
  onClose: () => void;
}

export default function PackImportPanel({
  url,
  onClose,
}: PackImportPanelProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const preview = useQuery({
    queryKey: queryKeys.packs.preview(url),
    queryFn: () => packsApi.previewUrl(url),
    retry: false,
    staleTime: Infinity,
  });
  const [downgradeConfirmed, setDowngradeConfirmed] = useState(false);
  const install = useAppMutation({
    mutationFn: (sha256: string) =>
      packsApi.install(sha256, downgradeConfirmed),
    onSuccess: async (pack) => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.packs.all });
      toast.success(t("packs.installed", { name: pack.name }));
      onClose();
    },
    onError: (error) =>
      toast.error(t("packs.installFailed"), {
        description: extractErrorMessage(error),
      }),
  });

  let host = url;
  try {
    host = new URL(url).host;
  } catch {
    // shown as given
  }

  return (
    <>
      <div className="space-y-3 px-8 py-4" data-testid="pack-import-panel">
        <p className="text-xs text-muted-foreground">
          {t("packs.source", { host })}
        </p>
        {preview.isLoading && (
          <p className="text-sm text-muted-foreground">
            {t("packs.verifying")}
          </p>
        )}
        {preview.error && (
          <div
            role="alert"
            className="rounded-lg bg-red-50 p-3 text-sm text-red-800 dark:bg-red-900/20 dark:text-red-200"
          >
            <p className="font-medium">{t("packs.rejected")}</p>
            <p className="mt-1 break-words text-xs">
              {extractErrorMessage(preview.error)}
            </p>
          </div>
        )}
        {preview.data && (
          <>
            <PackPreviewCard pack={preview.data} />
            {preview.data.installedVersion && (
              <p className="text-xs text-muted-foreground">
                {t("packs.replaces", {
                  version: preview.data.installedVersion,
                })}
              </p>
            )}
            <DowngradeConfirm
              pack={preview.data}
              confirmed={downgradeConfirmed}
              onConfirmedChange={setDowngradeConfirmed}
            />
          </>
        )}
      </div>
      <DialogFooter>
        <Button
          variant="outline"
          onClick={onClose}
          disabled={install.isPending}
        >
          {t("common.cancel")}
        </Button>
        <Button
          onClick={() => preview.data && install.mutate(preview.data.sha256)}
          disabled={
            !preview.data ||
            !installAllowed(preview.data, downgradeConfirmed) ||
            install.isPending
          }
        >
          {install.isPending ? t("packs.installing") : t("packs.install")}
        </Button>
      </DialogFooter>
    </>
  );
}
