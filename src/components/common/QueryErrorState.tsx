import { AlertTriangle, RotateCcw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { extractErrorMessage, translateCommandError } from "@/utils/errorUtils";

interface QueryErrorStateProps {
  /** What could not be loaded. */
  title: string;
  error: unknown;
  onRetry: () => void;
  retrying?: boolean;
  className?: string;
}

/**
 * A query that failed before it had data (CCS-288): shown instead of the
 * empty or zero state, which would look like a quiet period.
 */
export function QueryErrorState({
  title,
  error,
  onRetry,
  retrying = false,
  className,
}: QueryErrorStateProps) {
  const { t } = useTranslation();
  const detail = translateCommandError(error, t) || extractErrorMessage(error);

  return (
    <div
      role="alert"
      className={cn(
        "flex flex-col items-center justify-center gap-2 rounded-lg border border-destructive/30 bg-destructive/5 p-6 text-center",
        className,
      )}
    >
      <AlertTriangle className="h-5 w-5 text-destructive" />
      <p className="text-sm font-medium text-destructive">{title}</p>
      {detail && (
        <p className="max-w-md break-all text-xs text-muted-foreground select-text">
          {detail}
        </p>
      )}
      <Button
        type="button"
        size="sm"
        variant="outline"
        disabled={retrying}
        onClick={onRetry}
      >
        <RotateCcw className={cn("mr-1 h-4 w-4", retrying && "animate-spin")} />
        {t("common.retry")}
      </Button>
    </div>
  );
}
