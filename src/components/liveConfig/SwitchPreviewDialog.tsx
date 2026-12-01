import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { AlertTriangle, Loader2 } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { liveConfigApi } from "@/lib/api/liveConfig";
import type { AppId } from "@/lib/api";
import { extractErrorMessage } from "@/utils/errorUtils";
import { DiffView, fileName } from "./DiffView";
import { queryKeys } from "@/lib/query/keys";

interface SwitchPreviewDialogProps {
  appId: AppId;
  /** Target provider; `null` closes the dialog */
  provider: { id: string; name: string } | null;
  onConfirm: () => void;
  onCancel: () => void;
}

/**
 * LIVE-F1: shows what switching would write to the live config files (dry
 * run, secrets masked) and asks for confirmation.
 */
export function SwitchPreviewDialog({
  appId,
  provider,
  onConfirm,
  onCancel,
}: SwitchPreviewDialogProps) {
  const { t } = useTranslation();
  const open = provider !== null;
  const { data, isLoading, error } = useQuery({
    queryKey: queryKeys.liveConfigSwitchPreview(appId, provider?.id),
    queryFn: () => liveConfigApi.previewSwitch(appId, provider!.id),
    enabled: open,
    gcTime: 0,
    staleTime: 0,
  });

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onCancel()}>
      <DialogContent className="max-w-3xl" zIndex="alert">
        <DialogHeader>
          <DialogTitle>
            {t("liveConfig.preview.title", { name: provider?.name ?? "" })}
          </DialogTitle>
          <DialogDescription>
            {t("liveConfig.preview.description")}
          </DialogDescription>
        </DialogHeader>

        <div className="max-h-[60vh] overflow-y-auto space-y-3 px-6 py-4">
          {isLoading && (
            <div className="flex items-center gap-2 text-sm text-muted-foreground">
              <Loader2 className="h-4 w-4 animate-spin" />
              {t("liveConfig.preview.loading")}
            </div>
          )}
          {error && (
            <p className="text-sm text-red-600">
              {t("liveConfig.preview.failed", {
                error: extractErrorMessage(error),
              })}
            </p>
          )}
          {data && data.externalEdits.length > 0 && (
            <div className="flex gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 p-3 text-sm">
              <AlertTriangle className="h-4 w-4 shrink-0 text-amber-600 mt-0.5" />
              <span>
                {t("liveConfig.preview.externalEdits", {
                  files: data.externalEdits
                    .map((e) => fileName(e.path))
                    .join(", "),
                })}
              </span>
            </div>
          )}
          {data?.error && (
            <p className="text-sm text-red-600">
              {t("liveConfig.preview.dryRunError", { error: data.error })}
            </p>
          )}
          {data?.mode === "takeover" && (
            <p className="text-sm text-muted-foreground">
              {t("liveConfig.preview.takeover")}
            </p>
          )}
          {data?.mode === "unsupported" && (
            <p className="text-sm text-muted-foreground">
              {t("liveConfig.preview.unsupported")}
            </p>
          )}
          {data?.mode === "write" && data.files.length === 0 && !data.error && (
            <p className="text-sm text-muted-foreground">
              {t("liveConfig.preview.noFileChanges")}
            </p>
          )}
          {data?.files.map((file) => (
            <DiffView key={file.path} diff={file} />
          ))}
        </div>

        <DialogFooter>
          <Button variant="outline" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
          <Button onClick={onConfirm} disabled={isLoading}>
            {t("liveConfig.preview.confirm")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
