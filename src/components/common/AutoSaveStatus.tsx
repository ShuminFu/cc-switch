import { useTranslation } from "react-i18next";
import { AlertCircle, Check, Loader2 } from "lucide-react";
import type { AutoSaveStatus as Status } from "@/hooks/useAutoSave";
import { cn } from "@/lib/utils";

/**
 * UX-08: the saved / saving / error line of an auto-saving form. The live
 * region is always rendered so screen readers announce each change.
 */
export function AutoSaveStatus({
  status,
  error,
  className,
}: {
  status: Status;
  error?: string | null;
  className?: string;
}) {
  const { t } = useTranslation();
  return (
    <div
      role="status"
      aria-live="polite"
      className={cn(
        "flex min-h-5 items-center justify-end gap-1.5 text-xs",
        status === "error" ? "text-destructive" : "text-muted-foreground",
        className,
      )}
    >
      {(status === "pending" || status === "saving") && (
        <>
          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          {t("common.saving")}
        </>
      )}
      {status === "saved" && (
        <>
          <Check className="h-3.5 w-3.5 text-emerald-500" aria-hidden="true" />
          {t("common.autoSave.saved")}
        </>
      )}
      {status === "error" && (
        <>
          <AlertCircle className="h-3.5 w-3.5" aria-hidden="true" />
          {t("common.autoSave.failed", { error: error ?? "" })}
        </>
      )}
    </div>
  );
}

/** Inline validation message tied to a field via `aria-describedby`. */
export function FieldError({ id, message }: { id: string; message?: string }) {
  if (!message) return null;
  return (
    <p id={id} className="text-xs text-destructive">
      {message}
    </p>
  );
}
