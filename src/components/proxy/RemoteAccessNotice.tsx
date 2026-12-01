import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { remoteAccessApi } from "@/lib/api/remoteAccess";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import { proxyApi } from "@/lib/api/proxy";
import { copyText } from "@/lib/clipboard";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Whether a listen address is reachable only from this machine. */
export function isLoopbackAddress(address: string): boolean {
  const trimmed = address.trim().replace(/^\[/, "").replace(/\]$/, "");
  if (trimmed.toLowerCase() === "localhost") return true;
  if (/^127\.\d+\.\d+\.\d+$/.test(trimmed)) return true;
  return trimmed === "::1";
}

/**
 * Warning + access token shown when the proxy is configured to listen on a
 * network-reachable address. Remote clients must send the token as
 * `Authorization: Bearer <token>` or `x-api-key`.
 */
export function RemoteAccessNotice({
  listenAddress,
}: {
  listenAddress: string;
}) {
  const { t } = useTranslation();
  const [token, setToken] = useState<string | null>(null);
  const exposed =
    listenAddress.trim() !== "" && !isLoopbackAddress(listenAddress);

  useEffect(() => {
    if (!exposed) return;
    let cancelled = false;
    proxyApi
      .getRemoteAccessToken()
      .then((value) => {
        if (!cancelled) setToken(value);
      })
      .catch((error) => {
        console.error("Failed to load remote access token", error);
      });
    return () => {
      cancelled = true;
    };
  }, [exposed]);

  if (!exposed) return null;

  const handleCopy = async () => {
    if (!token) return;
    await copyText(token);
    toast.success(t("proxy.remoteAccess.copied"));
  };

  const handleRotate = async () => {
    try {
      setToken(await proxyApi.rotateRemoteAccessToken());
      toast.success(t("proxy.remoteAccess.rotated"));
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  return (
    <div
      role="alert"
      className="rounded-md border border-red-500/40 bg-red-500/10 p-3 text-xs space-y-2"
    >
      <p className="font-medium text-red-600 dark:text-red-400">
        {t("proxy.remoteAccess.warning")}
      </p>
      <p className="text-muted-foreground">
        {t("proxy.remoteAccess.tokenHelp")}
      </p>
      <p className="text-muted-foreground">{t("proxy.remote.noticeKeys")}</p>
      {token && (
        <div className="flex items-center gap-2">
          <code className="flex-1 truncate rounded bg-muted px-2 py-1 font-mono">
            {token}
          </code>
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={handleCopy}
          >
            {t("proxy.remoteAccess.copy")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={handleRotate}
          >
            {t("proxy.remoteAccess.rotate")}
          </Button>
        </div>
      )}
    </div>
  );
}

/**
 * MO-01: another process (the headless `cc-switch-cli proxy serve`) runs
 * the proxy on this database.
 */
export function RunningElsewhereNotice() {
  const { t } = useTranslation();
  const { data: info } = useQuery({
    queryKey: ["remoteAccess", "runningElsewhere"],
    queryFn: () => remoteAccessApi.getProxyRunningElsewhere(),
    refetchInterval: 10_000,
  });
  if (!info) return null;
  return (
    <div
      role="status"
      data-testid="proxy-running-elsewhere"
      className="rounded-md border border-amber-500/40 bg-amber-500/10 p-3 text-xs"
    >
      {t("proxy.remote.elsewhere", {
        kind: info.kind || "?",
        pid: info.pid,
        address: info.port > 0 ? `, ${info.address}:${info.port}` : "",
      })}
    </div>
  );
}
