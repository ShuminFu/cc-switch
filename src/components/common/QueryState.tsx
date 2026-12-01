import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { AlertCircle, Loader2, RotateCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { extractErrorMessage } from "@/utils/errorUtils";

/** The subset of a react-query result QueryState needs. */
export interface QueryLike {
  isLoading: boolean;
  isError: boolean;
  error?: unknown;
  data?: unknown;
  refetch: () => unknown;
}

/**
 * True when the query failed and there is nothing to show: the view must
 * render the error (never its empty state). A failed *background* refetch
 * keeps the last good data and is reported by the global toast instead.
 */
export function hasBlockingError(query: QueryLike): boolean {
  return query.isError && query.data === undefined;
}

interface QueryErrorProps {
  error: unknown;
  onRetry: () => unknown;
  className?: string;
  /** Smaller layout for table cells and popovers. */
  compact?: boolean;
}

/** UX-01: inline "could not load" message with a retry button. */
export function QueryError({
  error,
  onRetry,
  className,
  compact = false,
}: QueryErrorProps) {
  const { t } = useTranslation();
  const detail = extractErrorMessage(error);
  return (
    <div
      role="alert"
      data-testid="query-error"
      className={cn(
        "flex flex-col items-center justify-center gap-2 text-center",
        compact ? "py-4" : "py-10",
        className,
      )}
    >
      <div className="flex items-center gap-2 text-sm font-medium text-destructive">
        <AlertCircle className="h-4 w-4 shrink-0" aria-hidden="true" />
        <span>{t("common.loadFailed")}</span>
      </div>
      {detail ? (
        <p className="max-w-prose break-words text-xs text-muted-foreground">
          {detail}
        </p>
      ) : null}
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={() => void onRetry()}
        className="gap-1.5"
      >
        <RotateCw className="h-3.5 w-3.5" aria-hidden="true" />
        {t("common.retry")}
      </Button>
    </div>
  );
}

interface QueryStateProps {
  query: QueryLike;
  /** Whether the loaded data is empty (only consulted on success). */
  isEmpty?: boolean;
  loading?: ReactNode;
  empty?: ReactNode;
  children: ReactNode;
  errorClassName?: string;
  compact?: boolean;
}

/**
 * UX-01: loading / error + retry / empty / content, in that order, so a
 * rejected query can never be mistaken for "no data".
 */
export function QueryState({
  query,
  isEmpty = false,
  loading,
  empty,
  children,
  errorClassName,
  compact,
}: QueryStateProps) {
  const { t } = useTranslation();
  if (hasBlockingError(query)) {
    return (
      <QueryError
        error={query.error}
        onRetry={query.refetch}
        className={errorClassName}
        compact={compact}
      />
    );
  }
  if (query.isLoading) {
    return (
      <>
        {loading ?? (
          <div
            className="flex items-center justify-center py-10"
            role="status"
            aria-label={t("a11y.loading")}
          >
            <Loader2 className="h-5 w-5 animate-spin text-muted-foreground" />
          </div>
        )}
      </>
    );
  }
  if (isEmpty) return <>{empty}</>;
  return <>{children}</>;
}
