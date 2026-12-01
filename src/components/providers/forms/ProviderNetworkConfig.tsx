import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight, Network } from "lucide-react";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { cn } from "@/lib/utils";
import type { ProviderMeta } from "@/types";

/** RT-04 / RT-07: per-provider network settings used by the local proxy. */
export interface ProviderNetworkSettings {
  /** `direct`, an http(s)/socks5 URL, or empty for the global proxy. */
  outboundProxy: string;
  /** Path of a PEM file with extra trusted CA certificates. */
  caBundle: string;
  /** Context window in tokens (empty = built-in table). */
  contextWindow: string;
}

export const networkFromMeta = (
  meta: ProviderMeta | undefined,
): ProviderNetworkSettings => ({
  outboundProxy: meta?.outboundProxy ?? "",
  caBundle: meta?.caBundle ?? "",
  contextWindow: meta?.contextWindow != null ? String(meta.contextWindow) : "",
});

/** Meta fields for the settings (unset values are dropped). */
export function networkToMeta(
  settings: ProviderNetworkSettings,
): Pick<ProviderMeta, "outboundProxy" | "caBundle" | "contextWindow"> {
  const window = Number(settings.contextWindow.trim());
  return {
    outboundProxy: settings.outboundProxy.trim() || undefined,
    caBundle: settings.caBundle.trim() || undefined,
    contextWindow:
      settings.contextWindow.trim() !== "" &&
      Number.isInteger(window) &&
      window > 0
        ? window
        : undefined,
  };
}

/** Whether the proxy value is `direct` or a URL with a supported scheme. */
export function isValidOutboundProxy(value: string): boolean {
  const v = value.trim();
  if (!v || v.toLowerCase() === "direct") return true;
  return /^(https?|socks5h?):\/\/[^\s/]+/i.test(v);
}

interface Props {
  value: ProviderNetworkSettings;
  onChange: (value: ProviderNetworkSettings) => void;
}

export function ProviderNetworkConfig({ value, onChange }: Props) {
  const { t } = useTranslation();
  const configured = Boolean(
    value.outboundProxy || value.caBundle || value.contextWindow,
  );
  const [open, setOpen] = useState(configured);
  const proxyValid = isValidOutboundProxy(value.outboundProxy);

  return (
    <div className="rounded-lg border border-border/50 bg-muted/20">
      <button
        type="button"
        className="flex w-full items-center justify-between p-4 hover:bg-muted/30 transition-colors"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <div className="flex items-center gap-3">
          <Network className="h-4 w-4 text-muted-foreground" />
          <span className="font-medium">
            {t("providerAdvanced.network.title")}
          </span>
        </div>
        {open ? (
          <ChevronDown className="h-4 w-4 text-muted-foreground" />
        ) : (
          <ChevronRight className="h-4 w-4 text-muted-foreground" />
        )}
      </button>
      <div className={cn(open ? "block" : "hidden")}>
        <div className="border-t border-border/50 p-4 space-y-4">
          <p className="text-sm text-muted-foreground">
            {t("providerAdvanced.network.description")}
          </p>
          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div className="space-y-2">
              <Label htmlFor="provider-outbound-proxy">
                {t("providerAdvanced.network.outboundProxy")}
              </Label>
              <Input
                id="provider-outbound-proxy"
                value={value.outboundProxy}
                placeholder="http://proxy.corp:3128"
                autoComplete="off"
                onChange={(e) =>
                  onChange({ ...value, outboundProxy: e.target.value })
                }
              />
              <p
                className={cn(
                  "text-xs",
                  proxyValid ? "text-muted-foreground" : "text-red-600",
                )}
              >
                {proxyValid
                  ? t("providerAdvanced.network.outboundProxyHint")
                  : t("providerAdvanced.network.outboundProxyInvalid")}
              </p>
            </div>
            <div className="space-y-2">
              <Label htmlFor="provider-ca-bundle">
                {t("providerAdvanced.network.caBundle")}
              </Label>
              <Input
                id="provider-ca-bundle"
                value={value.caBundle}
                placeholder="/etc/ssl/corp-ca.pem"
                autoComplete="off"
                onChange={(e) =>
                  onChange({ ...value, caBundle: e.target.value })
                }
              />
              <p className="text-xs text-muted-foreground">
                {t("providerAdvanced.network.caBundleHint")}
              </p>
            </div>
            <div className="space-y-2">
              <Label htmlFor="provider-context-window">
                {t("providerAdvanced.network.contextWindow")}
              </Label>
              <Input
                id="provider-context-window"
                type="number"
                min={1}
                inputMode="numeric"
                value={value.contextWindow}
                placeholder="200000"
                onChange={(e) =>
                  onChange({ ...value, contextWindow: e.target.value })
                }
              />
              <p className="text-xs text-muted-foreground">
                {t("providerAdvanced.network.contextWindowHint")}
              </p>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
