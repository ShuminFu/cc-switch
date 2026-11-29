import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, Loader2, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { extractErrorMessage } from "@/utils/errorUtils";

interface QueryStateProps {
  isLoading: boolean;
  isError: boolean;
  error?: unknown;
  onRetry?: () => void;
  /** 数据为空时的占位；不传则直接渲染 children */
  isEmpty?: boolean;
  emptyText?: string;
  /** 占位容器高度等样式，使加载/错误态与真实内容尺寸一致 */
  className?: string;
  children: ReactNode;
}

/**
 * 查询状态统一外壳（USE-17 / UX-05）：加载中、出错（可重试）、空数据。
 */
export function QueryState({
  isLoading,
  isError,
  error,
  onRetry,
  isEmpty,
  emptyText,
  className,
  children,
}: QueryStateProps) {
  const { t } = useTranslation();
  const frame = cn(
    "flex flex-col items-center justify-center gap-3 rounded-xl border border-border/50 bg-card/40 p-6 text-center",
    className,
  );

  if (isLoading) {
    return (
      <div className={frame} aria-busy="true">
        <Loader2 className="h-8 w-8 animate-spin text-muted-foreground/30" />
      </div>
    );
  }

  if (isError) {
    const detail = extractErrorMessage(error);
    return (
      <div className={frame} role="alert">
        <AlertTriangle className="h-6 w-6 text-destructive" />
        <div className="space-y-1">
          <p className="text-sm font-medium">{t("common.loadFailed")}</p>
          {detail ? (
            <p className="max-w-md break-words text-xs text-muted-foreground">
              {detail}
            </p>
          ) : null}
        </div>
        {onRetry ? (
          <Button size="sm" variant="outline" onClick={onRetry}>
            <RefreshCw className="mr-1 h-3.5 w-3.5" />
            {t("common.retry")}
          </Button>
        ) : null}
      </div>
    );
  }

  if (isEmpty) {
    return (
      <div className={frame}>
        <p className="text-sm text-muted-foreground">
          {emptyText ?? t("common.noData")}
        </p>
      </div>
    );
  }

  return <>{children}</>;
}
