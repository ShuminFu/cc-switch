import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Copy, Eye, EyeOff, RefreshCw } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { proxyApi } from "@/lib/api/proxy";
import { extractErrorMessage } from "@/utils/errorUtils";

const LAN_TOKEN_KEY = ["proxy", "lanToken"] as const;

/**
 * FEAT-03: shown when the proxy listens beyond loopback. Requests from other
 * devices must carry this token in the `x-cc-switch-token` header.
 */
export function LanAccessToken() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [revealed, setRevealed] = useState(false);
  const [busy, setBusy] = useState(false);
  const { data: token } = useQuery({
    queryKey: LAN_TOKEN_KEY,
    queryFn: () => proxyApi.getLanToken(),
  });

  const copy = async () => {
    if (!token) return;
    try {
      await navigator.clipboard.writeText(token);
      toast.success(t("proxy.lanToken.copied"));
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  const regenerate = async () => {
    setBusy(true);
    try {
      const next = await proxyApi.regenerateLanToken();
      queryClient.setQueryData(LAN_TOKEN_KEY, next);
      toast.success(t("proxy.lanToken.regenerated"));
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-2 rounded-lg border border-yellow-500/40 bg-yellow-500/5 p-3">
      <Label htmlFor="lan-access-token">{t("proxy.lanToken.label")}</Label>
      <div className="flex gap-2">
        <Input
          id="lan-access-token"
          readOnly
          value={token ?? ""}
          type={revealed ? "text" : "password"}
          className="font-mono"
        />
        <Button
          type="button"
          variant="outline"
          size="icon"
          aria-label={t(revealed ? "a11y.hideSecret" : "a11y.showSecret")}
          onClick={() => setRevealed((v) => !v)}
        >
          {revealed ? (
            <EyeOff className="h-4 w-4" />
          ) : (
            <Eye className="h-4 w-4" />
          )}
        </Button>
        <Button
          type="button"
          variant="outline"
          size="icon"
          aria-label={t("a11y.copy")}
          onClick={() => void copy()}
        >
          <Copy className="h-4 w-4" />
        </Button>
        <Button
          type="button"
          variant="outline"
          size="icon"
          aria-label={t("proxy.lanToken.regenerate")}
          disabled={busy}
          onClick={() => void regenerate()}
        >
          <RefreshCw className="h-4 w-4" />
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("proxy.lanToken.description", { header: "x-cc-switch-token" })}
      </p>
    </div>
  );
}
