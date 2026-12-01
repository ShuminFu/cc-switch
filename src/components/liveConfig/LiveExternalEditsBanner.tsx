import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { FileWarning } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { liveConfigApi } from "@/lib/api/liveConfig";
import type { AppId } from "@/lib/api";
import { extractErrorMessage } from "@/utils/errorUtils";
import { DiffView, fileName } from "./DiffView";
import { queryKeys } from "@/lib/query/keys";

export const liveExternalEditsKey = (appId: AppId) =>
  queryKeys.liveConfigExternalEdits(appId);

/**
 * LIVE-F2: "Modified outside CC Switch" banner. Rechecked whenever the window
 * regains focus; offers Import (backfill into the current provider), Keep,
 * Discard (rewrite from the current provider, confirmed) and View diff.
 */
export function LiveExternalEditsBanner({ appId }: { appId: AppId }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [showDiff, setShowDiff] = useState(false);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [busy, setBusy] = useState(false);

  const { data: edits = [] } = useQuery({
    queryKey: liveExternalEditsKey(appId),
    queryFn: () => liveConfigApi.checkExternalEdits(appId),
    enabled: appId !== "claude-desktop",
    refetchOnWindowFocus: "always",
    staleTime: 0,
  });

  if (edits.length === 0) return null;

  const run = async (
    action: () => Promise<unknown>,
    success: string,
  ): Promise<void> => {
    setBusy(true);
    try {
      await action();
      toast.success(success);
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers(appId),
      });
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
      await queryClient.invalidateQueries({
        queryKey: liveExternalEditsKey(appId),
      });
    }
  };

  const files = edits.map((e) => fileName(e.path)).join(", ");

  return (
    <div className="mx-4 mt-2 flex flex-wrap items-center gap-3 rounded-lg border border-amber-500/40 bg-amber-500/10 px-4 py-2 text-sm">
      <FileWarning className="h-4 w-4 shrink-0 text-amber-600" />
      <div className="flex-1 min-w-0">
        <p className="font-medium">{t("liveConfig.external.title")}</p>
        <p className="text-xs text-muted-foreground truncate" title={files}>
          {t("liveConfig.external.description", { files })}
        </p>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" variant="ghost" onClick={() => setShowDiff(true)}>
          {t("liveConfig.external.viewDiff")}
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={busy}
          onClick={() =>
            void run(
              () => liveConfigApi.importExternalEdits(appId),
              t("liveConfig.external.imported"),
            )
          }
        >
          {t("liveConfig.external.import")}
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={busy}
          onClick={() =>
            void run(
              () => liveConfigApi.keepExternalEdits(appId),
              t("liveConfig.external.kept"),
            )
          }
        >
          {t("liveConfig.external.keep")}
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={busy}
          onClick={() => setConfirmDiscard(true)}
        >
          {t("liveConfig.external.discard")}
        </Button>
      </div>

      <Dialog open={showDiff} onOpenChange={setShowDiff}>
        <DialogContent className="max-w-3xl" zIndex="nested">
          <DialogHeader>
            <DialogTitle>{t("liveConfig.external.diffTitle")}</DialogTitle>
            <DialogDescription>
              {t("liveConfig.external.diffDescription")}
            </DialogDescription>
          </DialogHeader>
          <div className="max-h-[60vh] overflow-y-auto space-y-3 px-6 py-4">
            {edits.map((edit) => (
              <DiffView key={edit.path} diff={edit.diff} />
            ))}
          </div>
          <DialogFooter>
            <Button variant="outline" onClick={() => setShowDiff(false)}>
              {t("common.close")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <ConfirmDialog
        isOpen={confirmDiscard}
        title={t("liveConfig.external.discardTitle")}
        message={t("liveConfig.external.discardMessage", { files })}
        confirmText={t("liveConfig.external.discard")}
        onConfirm={async () => {
          setConfirmDiscard(false);
          await run(
            () => liveConfigApi.discardExternalEdits(appId),
            t("liveConfig.external.discarded"),
          );
        }}
        onCancel={() => setConfirmDiscard(false)}
      />
    </div>
  );
}
