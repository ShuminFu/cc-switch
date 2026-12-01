import { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, Copy, Loader2 } from "lucide-react";
import { toast } from "sonner";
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
import { Textarea } from "@/components/ui/textarea";
import { deeplinkApi } from "@/lib/api/deeplink";
import type { AppId } from "@/lib/api/types";
import type { Provider } from "@/types";
import { APP_ORDER, APP_PRODUCT_NAMES } from "@/config/appLabels";
import { copyText } from "@/lib/clipboard";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Apps a provider can be copied to (the deep-link importer's targets). */
const COPY_TARGETS: readonly AppId[] = APP_ORDER.filter(
  (app) => app !== "claude-desktop",
);

/**
 * FEAT-13: share a provider as a `ccswitch://` link (secrets left out unless
 * the user ticks the box, with a warning) or copy it to another app.
 */
export function ProviderShareDialog({
  open,
  onOpenChange,
  appId,
  provider,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  appId: AppId;
  provider: Provider;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const checkboxId = useId();
  const [includeSecrets, setIncludeSecrets] = useState(false);
  const [link, setLink] = useState("");
  const [loading, setLoading] = useState(false);
  const [copyingTo, setCopyingTo] = useState<AppId | null>(null);

  useEffect(() => {
    if (!open) {
      setIncludeSecrets(false);
      setLink("");
      return;
    }
    let cancelled = false;
    setLoading(true);
    deeplinkApi
      .buildProviderShareLink(appId, provider.id, includeSecrets)
      .then((url) => {
        if (!cancelled) setLink(url);
      })
      .catch((error) => {
        if (!cancelled)
          toast.error(
            t("provider.share.failed", {
              error: extractErrorMessage(error) || String(error),
            }),
          );
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, appId, provider.id, includeSecrets, t]);

  const handleCopyLink = async () => {
    await copyText(link);
    toast.success(t("provider.share.copied"), { closeButton: true });
  };

  const handleCopyTo = async (target: AppId) => {
    setCopyingTo(target);
    try {
      await deeplinkApi.copyProviderToApp(appId, provider.id, target);
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers.byApp(target),
      });
      toast.success(
        t("provider.share.copiedTo", {
          name: provider.name,
          app: APP_PRODUCT_NAMES[target],
        }),
        { closeButton: true },
      );
    } catch (error) {
      toast.error(
        t("provider.share.copyToFailed", {
          error: extractErrorMessage(error) || String(error),
        }),
      );
    } finally {
      setCopyingTo(null);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>
            {t("provider.share.title", { name: provider.name })}
          </DialogTitle>
          <DialogDescription>
            {t("provider.share.description")}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-4 px-6">
          <div className="flex items-center gap-2">
            <Checkbox
              id={checkboxId}
              checked={includeSecrets}
              onCheckedChange={(v) => setIncludeSecrets(v === true)}
            />
            <label htmlFor={checkboxId} className="text-sm">
              {t("provider.share.includeSecrets")}
            </label>
          </div>
          {includeSecrets && (
            <p
              role="alert"
              className="flex items-start gap-2 rounded-md border border-amber-500/40 bg-amber-500/10 p-2 text-xs text-amber-800 dark:text-amber-200"
            >
              <AlertTriangle className="h-4 w-4 shrink-0" />
              {t("provider.share.secretsWarning")}
            </p>
          )}
          <Textarea
            readOnly
            value={loading ? "" : link}
            aria-label={t("provider.share.linkLabel")}
            className="h-24 font-mono text-xs"
          />
          <div>
            <p className="mb-2 text-sm font-medium">
              {t("provider.share.copyTo")}
            </p>
            <div className="flex flex-wrap gap-2">
              {COPY_TARGETS.filter((app) => app !== appId).map((app) => (
                <Button
                  key={app}
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={copyingTo !== null}
                  onClick={() => void handleCopyTo(app)}
                >
                  {copyingTo === app && (
                    <Loader2 className="mr-1 h-3.5 w-3.5 animate-spin" />
                  )}
                  {APP_PRODUCT_NAMES[app]}
                </Button>
              ))}
            </div>
          </div>
        </div>
        <DialogFooter>
          <Button
            type="button"
            onClick={() => void handleCopyLink()}
            disabled={loading || !link}
          >
            <Copy className="mr-2 h-4 w-4" />
            {t("provider.share.copyLink")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
