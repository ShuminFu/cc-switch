import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Copy } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { proxyApi } from "@/lib/api/proxy";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";

const LAN_TLS_KEY = queryKeys.proxy.lanTls;

function PinRow({ label, value }: { label: string; value: string }) {
  const { t } = useTranslation();
  return (
    <div className="space-y-1">
      <p className="text-xs text-muted-foreground">{label}</p>
      <div className="flex items-start gap-2">
        <code className="flex-1 break-all rounded bg-muted px-2 py-1 font-mono text-[11px]">
          {value}
        </code>
        <Button
          type="button"
          variant="outline"
          size="icon"
          aria-label={t("proxy.lanTls.copyPin", { label })}
          onClick={() =>
            void navigator.clipboard
              .writeText(value)
              .then(() => toast.success(t("proxy.lanTls.copied")))
              .catch((error) => toast.error(extractErrorMessage(error)))
          }
        >
          <Copy className="h-4 w-4" />
        </Button>
      </div>
    </div>
  );
}

/**
 * SEC-09: an optional HTTPS listener for other devices, with a self-signed
 * certificate whose fingerprints are shown here so devices can pin it.
 * Taken-over apps on this computer keep using the plain loopback listener.
 */
export function ProxyLanTls() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [busy, setBusy] = useState(false);
  const { data: info } = useQuery({
    queryKey: LAN_TLS_KEY,
    queryFn: () => proxyApi.getLanTlsInfo(),
  });

  const toggle = async (enabled: boolean) => {
    setBusy(true);
    try {
      queryClient.setQueryData(
        LAN_TLS_KEY,
        await proxyApi.setLanTlsEnabled(enabled),
      );
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  const enabled = info?.enabled ?? false;
  return (
    <div className="space-y-2" data-testid="proxy-lan-tls">
      <div className="flex items-center justify-between gap-4">
        <div className="space-y-0.5">
          <Label htmlFor="proxy-lan-tls">{t("proxy.lanTls.label")}</Label>
          <p className="text-xs text-muted-foreground">
            {t("proxy.lanTls.description")}
          </p>
        </div>
        <Switch
          id="proxy-lan-tls"
          checked={enabled}
          disabled={busy || !info}
          onCheckedChange={(v) => void toggle(v)}
        />
      </div>
      {enabled && info && (
        <div className="space-y-2 rounded-md border border-border p-2">
          <p className="text-xs">
            {info.running
              ? t("proxy.lanTls.listening", { port: info.port })
              : t("proxy.lanTls.restartToApply", { port: info.port })}
          </p>
          {info.certSha256 && (
            <PinRow
              label={t("proxy.lanTls.certFingerprint")}
              value={info.certSha256}
            />
          )}
          {info.spkiSha256 && (
            <PinRow
              label={t("proxy.lanTls.publicKeyPin")}
              value={info.spkiSha256}
            />
          )}
        </div>
      )}
    </div>
  );
}
