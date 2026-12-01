/**
 * Review of a profile apply with its dry run (CCS-1303): the files and
 * rows the apply writes, and whether it ends the proxy takeover. Lazy
 * chunk; its copy is in the `lifecycle` feature locale.
 */
import { useTranslation } from "react-i18next";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import OperationPreviewPanel from "@/components/preview/OperationPreviewPanel";
import type { ProfileScope } from "@/lib/api/profiles";

export default function ProfileApplyReview({
  profileId,
  profileName,
  scope,
  busy,
  onConfirm,
  onCancel,
}: {
  profileId: string;
  profileName: string;
  scope: ProfileScope;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Dialog open onOpenChange={(open) => !open && onCancel()}>
      <DialogContent className="max-w-3xl" zIndex="alert">
        <DialogHeader>
          <DialogTitle>
            {t("operationPreview.profileApply.title", { name: profileName })}
          </DialogTitle>
          <DialogDescription>
            {t("operationPreview.profileApply.description")}
          </DialogDescription>
        </DialogHeader>
        <div className="px-6">
          <OperationPreviewPanel
            op={{ kind: "profileApply", profileId, scope }}
          />
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onCancel} disabled={busy}>
            {t("common.cancel")}
          </Button>
          <Button onClick={onConfirm} disabled={busy}>
            {t("operationPreview.profileApply.confirm")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
