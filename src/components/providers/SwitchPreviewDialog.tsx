/**
 * Preview of the files a provider switch writes (CCS-716). The backend runs
 * the real switch as a dry run, so the diff shown is exactly what the switch
 * writes. Lazy chunk, opened through `SwitchPreviewHost`.
 */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { FileDiff, Loader2, ShieldCheck } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { UnifiedDiffView } from "@/components/common/UnifiedDiffView";
import { RevealSecretsToggle } from "@/components/common/RevealSecretsToggle";
import { providersApi, type AppId } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";

interface SwitchPreviewDialogProps {
  app: AppId;
  providerId: string;
  providerName: string;
  onConfirm: () => void;
  onCancel: () => void;
}

export default function SwitchPreviewDialog({
  app,
  providerId,
  providerName,
  onConfirm,
  onCancel,
}: SwitchPreviewDialogProps) {
  const { t } = useTranslation();
  // CCS-907: keys are masked unless the user reveals them.
  const [reveal, setReveal] = useState(false);
  const preview = useQuery({
    queryKey: queryKeys.switchPreview(app, providerId, reveal),
    queryFn: () => providersApi.previewSwitch(providerId, app, reveal),
    gcTime: 0,
    staleTime: 0,
  });
  const data = preview.data;
  const changed = data?.files.filter((file) => file.changed) ?? [];

  return (
    <Dialog open onOpenChange={(open) => !open && onCancel()}>
      <DialogContent className="max-w-3xl" zIndex="alert">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <FileDiff className="h-5 w-5" />
            {t("switchPreview.title", { name: providerName })}
          </DialogTitle>
          <DialogDescription>
            {t("switchPreview.description")}
          </DialogDescription>
        </DialogHeader>

        {changed.length > 0 && (
          <div className="flex justify-end">
            <RevealSecretsToggle revealed={reveal} onChange={setReveal} />
          </div>
        )}

        <div className="max-h-[60vh] space-y-4 overflow-y-auto pr-1">
          {preview.isLoading && (
            <div className="flex items-center gap-2 text-sm text-muted-foreground">
              <Loader2 className="h-4 w-4 animate-spin" />
              {t("switchPreview.loading")}
            </div>
          )}
          {preview.error && (
            <p className="text-sm text-destructive">
              {t("switchPreview.failed", {
                error: extractErrorMessage(preview.error),
              })}
            </p>
          )}
          {data?.mode === "proxyHotSwitch" && (
            <p className="text-sm text-muted-foreground">
              {t("switchPreview.hotSwitch")}
            </p>
          )}
          {data?.mode === "write" && changed.length === 0 && (
            <p className="text-sm text-muted-foreground">
              {t("switchPreview.noChanges")}
            </p>
          )}
          {changed.map((file) => (
            <section key={file.path} className="space-y-1">
              <h4 className="break-all font-mono text-xs font-medium">
                {file.path}
                {!file.existed && (
                  <span className="ml-2 text-emerald-600">
                    {t("switchPreview.newFile")}
                  </span>
                )}
                {file.deleted && (
                  <span className="ml-2 text-destructive">
                    {t("switchPreview.deletedFile")}
                  </span>
                )}
              </h4>
              {file.diff ? (
                <UnifiedDiffView diff={file.diff} />
              ) : (
                <p className="text-xs text-muted-foreground">
                  {t("switchPreview.binary")}
                </p>
              )}
            </section>
          ))}
          {data && data.preservedUserKeys.length > 0 && (
            <section className="space-y-1">
              <h4 className="flex items-center gap-1 text-sm font-medium">
                <ShieldCheck className="h-4 w-4 text-emerald-600" />
                {t("switchPreview.preservedTitle")}
              </h4>
              <p className="text-xs text-muted-foreground">
                {t("switchPreview.preservedHint")}
              </p>
              <ul className="flex flex-wrap gap-1">
                {data.preservedUserKeys.map((key) => (
                  <li
                    key={key}
                    className="rounded bg-muted px-1.5 py-0.5 font-mono text-xs"
                  >
                    {key}
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>

        <DialogFooter>
          <Button variant="outline" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
          <Button onClick={onConfirm} disabled={preview.isLoading}>
            {t("switchPreview.confirm")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
