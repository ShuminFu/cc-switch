import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Copy, Eye, EyeOff, Plus, RefreshCw, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { proxyApi, type ProxyClientToken } from "@/lib/api/proxy";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";
import { ProxyLanTls } from "./ProxyLanTls";

const ACCESS_TOKEN_KEY = queryKeys.proxy.accessToken;
const LAN_ENABLED_KEY = queryKeys.proxy.lanClientsEnabled;
const CLIENT_TOKENS_KEY = queryKeys.proxy.clientTokens;
const LAN_TLS_KEY = queryKeys.proxy.lanTls;

async function copyToClipboard(value: string, done: string) {
  try {
    await navigator.clipboard.writeText(value);
    toast.success(done);
  } catch (error) {
    toast.error(extractErrorMessage(error));
  }
}

function SecretField({
  id,
  value,
  onRegenerate,
  regenerateLabel,
  busy,
}: {
  id: string;
  value: string;
  onRegenerate?: () => void;
  regenerateLabel?: string;
  busy?: boolean;
}) {
  const { t } = useTranslation();
  const [revealed, setRevealed] = useState(false);
  return (
    <div className="flex gap-2">
      <Input
        id={id}
        readOnly
        value={value}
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
        onClick={() =>
          void copyToClipboard(value, t("proxy.accessToken.copied"))
        }
      >
        <Copy className="h-4 w-4" />
      </Button>
      {onRegenerate && (
        <Button
          type="button"
          variant="outline"
          size="icon"
          aria-label={regenerateLabel}
          disabled={busy}
          onClick={onRegenerate}
        >
          <RefreshCw className="h-4 w-4" />
        </Button>
      )}
    </div>
  );
}

/**
 * FEAT-03: every request to the local proxy must carry the per-install access
 * token (written into taken-over CLI configs automatically). Other devices on
 * the network are only accepted when LAN clients are allowed, each with its
 * own revocable token.
 */
export function ProxyAccessTokens() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [newClientName, setNewClientName] = useState("");

  const { data: accessToken } = useQuery({
    queryKey: ACCESS_TOKEN_KEY,
    queryFn: () => proxyApi.getAccessToken(),
  });
  const { data: lanEnabled = false } = useQuery({
    queryKey: LAN_ENABLED_KEY,
    queryFn: () => proxyApi.getLanClientsEnabled(),
  });
  const { data: clients = [] } = useQuery({
    queryKey: CLIENT_TOKENS_KEY,
    queryFn: () => proxyApi.listClientTokens(),
  });
  const { data: lanTls } = useQuery({
    queryKey: LAN_TLS_KEY,
    queryFn: () => proxyApi.getLanTlsInfo(),
    enabled: lanEnabled,
  });

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    try {
      await fn();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  const regenerate = () =>
    run(async () => {
      const next = await proxyApi.regenerateAccessToken();
      queryClient.setQueryData(ACCESS_TOKEN_KEY, next);
      toast.success(t("proxy.accessToken.regenerated"));
    });

  const toggleLan = (enabled: boolean) =>
    run(async () => {
      await proxyApi.setLanClientsEnabled(enabled);
      queryClient.setQueryData(LAN_ENABLED_KEY, enabled);
    });

  const addClient = () =>
    run(async () => {
      const name = newClientName.trim();
      if (!name) return;
      const created = await proxyApi.createClientToken(name);
      queryClient.setQueryData<ProxyClientToken[]>(
        CLIENT_TOKENS_KEY,
        (prev) => [...(prev ?? []), created],
      );
      setNewClientName("");
      toast.success(t("proxy.accessToken.clientCreated", { name }));
    });

  const revokeClient = (client: ProxyClientToken) =>
    run(async () => {
      await proxyApi.revokeClientToken(client.id);
      queryClient.setQueryData<ProxyClientToken[]>(CLIENT_TOKENS_KEY, (prev) =>
        (prev ?? []).filter((c) => c.id !== client.id),
      );
      toast.success(
        t("proxy.accessToken.clientRevoked", { name: client.name }),
      );
    });

  return (
    <div className="space-y-4 rounded-lg border border-border p-3">
      <div className="space-y-2">
        <Label htmlFor="proxy-access-token">
          {t("proxy.accessToken.label")}
        </Label>
        <SecretField
          id="proxy-access-token"
          value={accessToken ?? ""}
          onRegenerate={() => void regenerate()}
          regenerateLabel={t("proxy.accessToken.regenerate")}
          busy={busy}
        />
        <p className="text-xs text-muted-foreground">
          {t("proxy.accessToken.description", { header: "x-cc-switch-token" })}
        </p>
      </div>

      <div className="flex items-center justify-between gap-4">
        <div className="space-y-0.5">
          <Label htmlFor="proxy-allow-lan">
            {t("proxy.accessToken.allowLan")}
          </Label>
          <p className="text-xs text-muted-foreground">
            {t("proxy.accessToken.allowLanDescription")}
          </p>
        </div>
        <Switch
          id="proxy-allow-lan"
          checked={lanEnabled}
          disabled={busy}
          onCheckedChange={(v) => void toggleLan(v)}
        />
      </div>

      {lanEnabled && (
        <div className="space-y-2" data-testid="proxy-client-tokens">
          {!lanTls?.enabled && (
            <p
              role="alert"
              className="rounded-md border border-amber-500/40 bg-amber-500/10 p-2 text-xs text-amber-700 dark:text-amber-400"
            >
              {t("proxy.accessToken.plaintextWarning")}
            </p>
          )}
          <ProxyLanTls />
          <Label>{t("proxy.accessToken.clientsTitle")}</Label>
          {clients.length === 0 && (
            <p className="text-xs text-muted-foreground">
              {t("proxy.accessToken.noClients")}
            </p>
          )}
          <ul className="space-y-2">
            {clients.map((client) => (
              <li key={client.id} className="space-y-1">
                <div className="flex items-center justify-between text-sm">
                  <span className="font-medium">{client.name}</span>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    disabled={busy}
                    aria-label={t("proxy.accessToken.revoke", {
                      name: client.name,
                    })}
                    onClick={() => void revokeClient(client)}
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </div>
                <SecretField
                  id={`proxy-client-${client.id}`}
                  value={client.token}
                />
                <p className="text-xs text-muted-foreground">
                  {client.lastUsedAt
                    ? t("proxy.accessToken.lastUsed", {
                        time: new Date(
                          client.lastUsedAt * 1000,
                        ).toLocaleString(),
                        peer: client.lastPeer ?? "?",
                      })
                    : t("proxy.accessToken.notUsedYet")}
                </p>
              </li>
            ))}
          </ul>
          <div className="flex gap-2">
            <Input
              aria-label={t("proxy.accessToken.clientName")}
              placeholder={t("proxy.accessToken.clientName")}
              value={newClientName}
              onChange={(e) => setNewClientName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void addClient();
              }}
            />
            <Button
              type="button"
              variant="outline"
              disabled={busy || newClientName.trim() === ""}
              onClick={() => void addClient()}
            >
              <Plus className="mr-1 h-4 w-4" />
              {t("proxy.accessToken.addClient")}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
