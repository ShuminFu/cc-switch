import { useTranslation } from "react-i18next";
import { AlertCircle, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { extractErrorMessage } from "@/utils/errorUtils";

interface UsageQueryErrorProps {
  error: unknown;
  onRetry: () => void;
  className?: string;
}

/**
 * Shown in place of a usage widget's content when its query failed and there
 * is no previously loaded data to fall back to. Without it a failure looks
 * exactly like "no usage" (zeros / empty tables).
 *
 * Deliberately not a toast: the dashboard can auto-refresh every few seconds.
 */
export function UsageQueryError({
  error,
  onRetry,
  className,
}: UsageQueryErrorProps) {
  const { t } = useTranslation();
  const detail = extractErrorMessage(error);

  return (
    <div
      role="alert"
      className={cn(
        "flex flex-col items-center justify-center gap-3 rounded-lg border border-red-500/30 bg-red-500/10 p-6 text-center text-sm text-red-700 dark:text-red-300",
        className,
      )}
    >
      <div className="flex items-center gap-2 font-medium">
        <AlertCircle className="h-4 w-4 shrink-0" aria-hidden="true" />
        <span>{t("usage.queryFailed")}</span>
      </div>
      {detail && (
        <p className="max-w-full whitespace-pre-wrap break-all text-xs opacity-90">
          {detail}
        </p>
      )}
      <Button type="button" variant="outline" size="sm" onClick={onRetry}>
        <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
        {t("common.retry")}
      </Button>
    </div>
  );
}

interface UsageStaleDataNoteProps {
  error?: unknown;
  className?: string;
}

/**
 * One-line muted note for a failed background refetch while previously
 * loaded data is still on screen.
 */
export function UsageStaleDataNote({
  error,
  className,
}: UsageStaleDataNoteProps) {
  const { t } = useTranslation();
  const detail = extractErrorMessage(error);

  return (
    <p
      role="status"
      title={detail || undefined}
      className={cn(
        "flex items-center gap-1.5 text-xs text-muted-foreground",
        className,
      )}
    >
      <AlertCircle className="h-3 w-3 shrink-0" aria-hidden="true" />
      <span>{t("usage.staleData")}</span>
    </p>
  );
}
