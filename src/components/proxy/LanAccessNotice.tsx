import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { AlertTriangle, Copy, Eye, EyeOff, RefreshCw } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { proxyApi } from "@/lib/api/proxy";
import { extractErrorMessage } from "@/utils/errorUtils";
import { queryKeys } from "@/lib/query/keys";

const LOOPBACK_ADDRESSES = new Set(["127.0.0.1", "::1", "localhost", ""]);

/** 监听地址是否只允许本机访问 */
export function isLoopbackListenAddress(address: string): boolean {
  const a = address
    .trim()
    .toLowerCase()
    .replace(/^\[|\]$/g, "");
  return LOOPBACK_ADDRESSES.has(a) || a.startsWith("127.");
}

/**
 * 监听非回环地址时的安全提示（SEC-02）：
 * 局域网内其他机器的请求必须携带访问令牌，否则会被代理拒绝。
 */
export function LanAccessNotice({ listenAddress }: { listenAddress: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [revealed, setRevealed] = useState(false);
  const exposed = !isLoopbackListenAddress(listenAddress);

  const { data: token } = useQuery({
    queryKey: queryKeys.proxyAccessToken,
    queryFn: () => proxyApi.getProxyAccessToken(),
    enabled: exposed,
    staleTime: Infinity,
  });

  if (!exposed) return null;

  const copy = async () => {
    if (!token) return;
    try {
      await navigator.clipboard.writeText(token);
      toast.success(t("proxy.lanAccess.copied"));
    } catch (e) {
      toast.error(extractErrorMessage(e));
    }
  };

  const rotate = async () => {
    try {
      const next = await proxyApi.rotateProxyAccessToken();
      queryClient.setQueryData(queryKeys.proxyAccessToken, next);
      toast.success(t("proxy.lanAccess.rotated"));
    } catch (e) {
      toast.error(extractErrorMessage(e));
    }
  };

  const display = token
    ? revealed
      ? token
      : `${token.slice(0, 8)}${"•".repeat(16)}`
    : "…";

  return (
    <div
      role="alert"
      className="rounded-md border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900 dark:border-amber-700 dark:bg-amber-950/30 dark:text-amber-200"
    >
      <div className="flex items-start gap-2">
        <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" aria-hidden />
        <div className="space-y-2">
          <p>{t("proxy.lanAccess.warning", { address: listenAddress })}</p>
          <div className="flex flex-wrap items-center gap-2">
            <code className="rounded bg-background/60 px-2 py-1 font-mono text-xs">
              {display}
            </code>
            <Button
              type="button"
              size="icon"
              variant="ghost"
              aria-label={t(
                revealed ? "proxy.lanAccess.hide" : "proxy.lanAccess.reveal",
              )}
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
              size="icon"
              variant="ghost"
              aria-label={t("proxy.lanAccess.copy")}
              onClick={copy}
            >
              <Copy className="h-4 w-4" />
            </Button>
            <Button type="button" size="sm" variant="outline" onClick={rotate}>
              <RefreshCw className="mr-1 h-3 w-3" />
              {t("proxy.lanAccess.rotate")}
            </Button>
          </div>
          <p className="text-xs opacity-80">{t("proxy.lanAccess.howTo")}</p>
        </div>
      </div>
    </div>
  );
}
