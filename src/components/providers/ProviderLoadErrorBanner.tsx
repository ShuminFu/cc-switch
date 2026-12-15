import { AlertTriangle, RotateCcw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { extractErrorMessage, translateCommandError } from "@/utils/errorUtils";

interface ProviderLoadErrorBannerProps {
  error: unknown;
  /** True when the last loaded list is still shown below the banner. */
  showingLastList: boolean;
  onRetry?: () => void;
  retrying?: boolean;
}

/**
 * Shown when loading the provider list fails (CCS-264). A transient IPC or
 * database error must not look like "no providers": with a previously loaded
 * list the list stays visible below this banner; without one, this replaces
 * the empty/import state.
 */
export function ProviderLoadErrorBanner({
  error,
  showingLastList,
  onRetry,
  retrying = false,
}: ProviderLoadErrorBannerProps) {
  const { t } = useTranslation();
  const detail = translateCommandError(error, t) || extractErrorMessage(error);

  return (
    <Alert variant="destructive" data-testid="provider-load-error">
      <AlertTriangle className="h-4 w-4" />
      <AlertTitle>
        {showingLastList
          ? t("provider.refreshFailed")
          : t("provider.loadFailed")}
      </AlertTitle>
      <AlertDescription className="space-y-3">
        {detail && <p className="break-all select-text">{detail}</p>}
        {onRetry && (
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={retrying}
            onClick={onRetry}
          >
            <RotateCcw
              className={cn("mr-1 h-4 w-4", retrying && "animate-spin")}
            />
            {t("common.retry")}
          </Button>
        )}
      </AlertDescription>
    </Alert>
  );
}
