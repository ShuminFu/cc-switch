import { useMemo } from "react";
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
import { Checkbox } from "@/components/ui/checkbox";
import { Label } from "@/components/ui/label";
import { cn } from "@/lib/utils";
import { diffLines, withContext } from "@/lib/lineDiff";
import type { LiveChangePreview, LiveFileChange } from "@/lib/api";

function FileDiff({ file }: { file: LiveFileChange }) {
  const { t } = useTranslation();
  const rows = useMemo(
    () => withContext(diffLines(file.before, file.after)),
    [file.before, file.after],
  );
  const status =
    file.before === null
      ? t("ux.review.created")
      : file.after === null
        ? t("ux.review.deleted")
        : t("ux.review.modified");
  return (
    <section aria-label={file.path} className="rounded-lg border border-border">
      <header className="flex items-center justify-between gap-2 border-b border-border bg-muted/40 px-3 py-1.5 text-xs">
        <code className="truncate font-mono">{file.path}</code>
        <span className="shrink-0 text-muted-foreground">{status}</span>
      </header>
      <pre className="max-h-72 overflow-auto p-2 text-[11px] leading-5">
        {rows.map((row, idx) =>
          row.type === "skip" ? (
            <div key={idx} className="text-muted-foreground">
              {t("ux.review.unchangedLines", { count: row.count })}
            </div>
          ) : (
            <div
              key={idx}
              className={cn(
                row.type === "add" &&
                  "bg-emerald-500/15 text-emerald-800 dark:text-emerald-300",
                row.type === "del" &&
                  "bg-red-500/15 text-red-800 dark:text-red-300",
              )}
            >
              <span aria-hidden="true">
                {row.type === "add" ? "+ " : row.type === "del" ? "- " : "  "}
              </span>
              <span className="sr-only">
                {row.type === "add"
                  ? t("ux.review.added")
                  : row.type === "del"
                    ? t("ux.review.removed")
                    : ""}
              </span>
              {row.text}
            </div>
          ),
        )}
      </pre>
    </section>
  );
}

interface LiveChangeReviewDialogProps {
  open: boolean;
  title: string;
  preview: LiveChangePreview | null;
  /** Omit both to hide the "always review" checkbox. */
  alwaysReview?: boolean;
  onAlwaysReviewChange?: (value: boolean) => void;
  onConfirm: () => void;
  onCancel: () => void;
}

/** Per-file diff of what an action will write, secrets masked (UX-07). */
export function LiveChangeReviewDialog({
  open,
  title,
  preview,
  alwaysReview,
  onAlwaysReviewChange,
  onConfirm,
  onCancel,
}: LiveChangeReviewDialogProps) {
  const { t } = useTranslation();
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onCancel()}>
      <DialogContent className="max-w-3xl" zIndex="alert">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{t("ux.review.description")}</DialogDescription>
        </DialogHeader>
        <div className="max-h-[60vh] space-y-3 overflow-y-auto px-6 py-4">
          {preview?.files.length === 0 && (
            <p className="text-sm text-muted-foreground">
              {t("ux.review.noChanges")}
            </p>
          )}
          {preview?.files.map((file) => (
            <FileDiff key={file.path} file={file} />
          ))}
        </div>
        <DialogFooter className="flex-col items-stretch gap-3 sm:flex-row sm:items-center sm:justify-between">
          {onAlwaysReviewChange ? (
            <div className="flex items-center gap-2">
              <Checkbox
                id="ux-always-review"
                checked={alwaysReview === true}
                onCheckedChange={(v) => onAlwaysReviewChange(v === true)}
              />
              <Label htmlFor="ux-always-review" className="text-sm">
                {t("ux.review.alwaysReview")}
              </Label>
            </div>
          ) : (
            <span />
          )}
          <div className="flex gap-2">
            <Button variant="outline" onClick={onCancel}>
              {t("common.cancel")}
            </Button>
            <Button onClick={onConfirm}>{t("ux.review.apply")}</Button>
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
