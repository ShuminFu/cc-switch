import { useEffect, useState, type Ref } from "react";
import { Copy, Loader2, RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { proxyApi } from "@/lib/api/proxy";
import { copyText } from "@/lib/clipboard";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Show the first and last 4 characters of the random part only. */
export function maskCallerToken(token: string): string {
  const prefix = "PROXY_MANAGED_";
  const secret = token.startsWith(prefix) ? token.slice(prefix.length) : token;
  if (secret.length <= 8) return `${prefix}••••`;
  return `${prefix}${secret.slice(0, 4)}••••${secret.slice(-4)}`;
}

/** `rowRef` lets the exposed-bind warning focus the row (CCS-295). */
export function CallerTokenRow({ rowRef }: { rowRef?: Ref<HTMLDivElement> }) {
  const { t } = useTranslation();
  const [token, setToken] = useState<string | null>(null);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [rotating, setRotating] = useState(false);

  useEffect(() => {
    let cancelled = false;
    proxyApi
      .getProxyCallerToken()
      .then((value) => {
        if (!cancelled) setToken(value);
      })
      .catch((error) => {
        if (!cancelled) {
          toast.error(t("proxy.settings.fields.callerToken.loadFailed"), {
            description: extractErrorMessage(error),
          });
        }
      });
    return () => {
      cancelled = true;
    };
    // Load once on mount; `t` only formats the error toast.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const handleCopy = async () => {
    if (!token) return;
    try {
      await copyText(token);
      toast.success(t("proxy.settings.fields.callerToken.copied"), {
        closeButton: true,
      });
    } catch {
      toast.error(t("proxy.settings.fields.callerToken.copyFailed"));
    }
  };

  const handleRotate = async () => {
    setRotating(true);
    try {
      setToken(await proxyApi.rotateProxyCallerToken());
      toast.success(t("proxy.settings.fields.callerToken.rotated"), {
        closeButton: true,
      });
    } catch (error) {
      toast.error(t("proxy.settings.fields.callerToken.rotateFailed"), {
        description: extractErrorMessage(error),
      });
      // The token may have rotated even if a live config failed to update.
      proxyApi
        .getProxyCallerToken()
        .then(setToken)
        .catch(() => undefined);
    } finally {
      setRotating(false);
      setConfirmOpen(false);
    }
  };

  return (
    <div
      ref={rowRef}
      id="proxy-caller-token"
      role="group"
      aria-labelledby="proxy-caller-token-label"
      tabIndex={-1}
      className="mt-2 rounded-md border border-border bg-background/60 px-3 py-2 space-y-2 outline-none focus:ring-2 focus:ring-primary/60"
    >
      <div className="space-y-0.5">
        <Label id="proxy-caller-token-label" className="text-sm font-medium">
          {t("proxy.settings.fields.callerToken.label")}
        </Label>
        <p className="text-xs text-muted-foreground">
          {t("proxy.settings.fields.callerToken.description")}
        </p>
      </div>
      <div className="flex items-center gap-2">
        <code
          className="flex-1 truncate rounded bg-muted px-2 py-1 text-xs font-mono"
          data-testid="proxy-caller-token-masked"
        >
          {token ? maskCallerToken(token) : "…"}
        </code>
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={handleCopy}
          disabled={!token}
        >
          <Copy className="mr-1 h-3.5 w-3.5" />
          {t("proxy.settings.fields.callerToken.copy")}
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={() => setConfirmOpen(true)}
          disabled={!token || rotating}
        >
          {rotating ? (
            <Loader2 className="mr-1 h-3.5 w-3.5 animate-spin" />
          ) : (
            <RefreshCw className="mr-1 h-3.5 w-3.5" />
          )}
          {t("proxy.settings.fields.callerToken.rotate")}
        </Button>
      </div>
      <ConfirmDialog
        isOpen={confirmOpen}
        title={t("proxy.settings.fields.callerToken.rotateConfirmTitle")}
        message={t("proxy.settings.fields.callerToken.rotateConfirmMessage")}
        confirmText={t("proxy.settings.fields.callerToken.rotate")}
        pending={rotating}
        onConfirm={() => void handleRotate()}
        onCancel={() => setConfirmOpen(false)}
      />
    </div>
  );
}
