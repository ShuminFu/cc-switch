/** Review of a project binding with its dry run (CCS-1303). */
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
import { LazyOperationPreview } from "@/components/preview/LazyOperationPreview";
import type { AppId } from "@/lib/api";
import type { ProjectBindingMode } from "@/lib/api/providers";

export function ProjectBindReviewDialog({
  binding,
  busy,
  onConfirm,
  onCancel,
}: {
  binding: {
    path: string;
    app: AppId;
    providerId: string;
    mode: ProjectBindingMode;
  } | null;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Dialog open={!!binding} onOpenChange={(open) => !open && onCancel()}>
      <DialogContent className="max-w-3xl" zIndex="alert">
        <DialogHeader>
          <DialogTitle className="break-all">
            {t("operationPreview.projectBind.title", {
              path: binding?.path ?? "",
            })}
          </DialogTitle>
          <DialogDescription>
            {t("operationPreview.projectBind.description")}
          </DialogDescription>
        </DialogHeader>
        {binding && (
          <div className="px-6">
            <LazyOperationPreview
              op={{
                kind: "projectBind",
                ...binding,
                excludeFromGit: false,
              }}
            />
          </div>
        )}
        <DialogFooter>
          <Button variant="outline" onClick={onCancel} disabled={busy}>
            {t("common.cancel")}
          </Button>
          <Button onClick={onConfirm} disabled={busy}>
            {t("projectBindings.bind")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
