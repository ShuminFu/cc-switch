import { useState } from "react";
import { Eye, EyeOff, KeyRound } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { copyText } from "@/lib/clipboard";
import {
  useGlobalProxyConfig,
  useRegenerateProxyAccessToken,
  useSetProxyRequireLocalToken,
} from "@/lib/query/proxy";
import { extractErrorMessage } from "@/utils/errorUtils";

/**
 * Access token and strict mode of the local proxy (CCS-048): show / copy /
 * regenerate the token (CCS-015 step 4) and require it from local clients.
 */
export function ProxyAccessSection() {
  const { t } = useTranslation();
  const { data: config } = useGlobalProxyConfig();
  const regenerate = useRegenerateProxyAccessToken();
  const setStrict = useSetProxyRequireLocalToken();
  const [showToken, setShowToken] = useState(false);
  const [confirmRegenerate, setConfirmRegenerate] = useState(false);
  const token = config?.accessToken;

  const handleCopy = async () => {
    if (!token) return;
    try {
      await copyText(token);
      toast.success(t("proxy.settings.lanExposure.tokenCopied"), {
        closeButton: true,
      });
    } catch (error) {
      toast.error(extractErrorMessage(error) || String(error));
    }
  };

  return (
    <div className="space-y-3" data-testid="proxy-access-section">
      <div className="flex items-center gap-2">
        <KeyRound className="h-3.5 w-3.5 text-muted-foreground" />
        <p className="text-xs text-muted-foreground">
          {t("proxy.settings.access.title")}
        </p>
      </div>
      <div className="flex items-center justify-between gap-3 rounded-md border border-border bg-background/60 px-3 py-2">
        <div className="space-y-0.5">
          <Label
            htmlFor="proxy-require-local-token"
            className="text-sm font-medium"
          >
            {t("proxy.settings.access.strictLabel")}
          </Label>
          <p className="text-xs text-muted-foreground">
            {t("proxy.settings.access.strictDescription")}
          </p>
        </div>
        <Switch
          id="proxy-require-local-token"
          checked={config?.requireLocalToken ?? false}
          onCheckedChange={(checked) => setStrict.mutate(checked)}
          disabled={setStrict.isPending || !config}
        />
      </div>
      {token ? (
        <div className="space-y-1">
          <Label htmlFor="proxy-access-token-local" className="text-xs">
            {t("proxy.settings.lanExposure.tokenLabel")}
          </Label>
          <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
            <Input
              id="proxy-access-token-local"
              readOnly
              type={showToken ? "text" : "password"}
              value={token}
              className="flex-1 font-mono text-xs"
              onFocus={(e) => e.currentTarget.select()}
            />
            <div className="flex gap-2">
              <Button
                size="sm"
                variant="outline"
                onClick={() => setShowToken((v) => !v)}
                aria-label={
                  showToken
                    ? t("proxy.settings.access.hide")
                    : t("proxy.settings.access.show")
                }
              >
                {showToken ? (
                  <EyeOff className="h-3.5 w-3.5" />
                ) : (
                  <Eye className="h-3.5 w-3.5" />
                )}
              </Button>
              <Button size="sm" variant="outline" onClick={handleCopy}>
                {t("common.copy")}
              </Button>
              <Button
                size="sm"
                variant="outline"
                onClick={() => setConfirmRegenerate(true)}
                disabled={regenerate.isPending}
              >
                {t("proxy.settings.access.regenerate")}
              </Button>
            </div>
          </div>
        </div>
      ) : null}
      <ConfirmDialog
        isOpen={confirmRegenerate}
        title={t("proxy.settings.access.regenerateConfirmTitle")}
        message={t("proxy.settings.access.regenerateConfirmMessage")}
        confirmText={t("proxy.settings.access.regenerate")}
        variant="destructive"
        pending={regenerate.isPending}
        onConfirm={() => {
          regenerate.mutate(undefined, {
            onSettled: () => setConfirmRegenerate(false),
          });
        }}
        onCancel={() => setConfirmRegenerate(false)}
      />
    </div>
  );
}
