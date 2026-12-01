import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { TerminalSquare } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { ToolLifecyclePreview } from "@/lib/api/settings";

interface ToolCommandConfirmDialogProps {
  isOpen: boolean;
  preview: ToolLifecyclePreview | null;
  toolLabels: string[];
  onConfirm: () => void;
  onCancel: () => void;
}

/**
 * SEC-11: installers run shell scripts downloaded from the vendor (or a
 * pinned commit of a third-party repository). Show the exact command and
 * where it downloads code from before anything runs.
 */
export function ToolCommandConfirmDialog({
  isOpen,
  preview,
  toolLabels,
  onConfirm,
  onCancel,
}: ToolCommandConfirmDialogProps) {
  const { t } = useTranslation();
  return (
    <Dialog
      open={isOpen}
      onOpenChange={(open) => {
        if (!open) onCancel();
      }}
    >
      <DialogContent className="max-w-lg" zIndex="alert">
        <DialogHeader className="space-y-2 border-b-0 bg-transparent pb-0">
          <DialogTitle className="flex items-center gap-2 text-base font-semibold">
            <TerminalSquare className="h-5 w-5 text-amber-500" />
            {t("settings.toolInstallConfirm.title", {
              tools: toolLabels.join(", "),
            })}
          </DialogTitle>
          <DialogDescription className="text-sm leading-relaxed">
            {t("settings.toolInstallConfirm.hint")}
          </DialogDescription>
        </DialogHeader>

        {preview && preview.sources.length > 0 && (
          <div className="space-y-1 text-xs">
            <div className="font-medium">
              {t("settings.toolInstallConfirm.sources")}
            </div>
            <ul className="flex flex-wrap gap-1.5">
              {preview.sources.map((host) => (
                <li key={host}>
                  <code className="rounded-sm bg-muted px-1.5 py-0.5">
                    {host}
                  </code>
                </li>
              ))}
            </ul>
          </div>
        )}
        <pre
          data-testid="tool-command-preview"
          className="max-h-[40vh] overflow-auto whitespace-pre-wrap break-all rounded-md border bg-muted/50 p-2 font-mono text-[11px]"
        >
          {preview?.command}
        </pre>

        <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button variant="outline" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
          <Button onClick={onConfirm}>
            {t("settings.toolInstallConfirm.run")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
