import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Copy, KeyRound, QrCode, Trash2 } from "lucide-react";
import { toast } from "@/lib/toast";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { copyText } from "@/lib/clipboard";
import {
  CLIENT_KEY_SCOPES,
  remoteAccessApi,
  type ClientKeyRecord,
  type ClientKeyScope,
  type PairingInfo,
} from "@/lib/api/remoteAccess";
import { extractErrorMessage } from "@/utils/errorUtils";

const keysKey = ["remoteAccess", "keys"] as const;
const dashboardKey = ["remoteAccess", "dashboard"] as const;

function svgDataUrl(svg: string): string {
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

function formatTime(seconds: number, lang: string): string {
  return new Date(seconds * 1000).toLocaleString(lang);
}

/** MO-03: dashboard switch. */
function DashboardToggle() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: enabled = false } = useQuery({
    queryKey: dashboardKey,
    queryFn: () => remoteAccessApi.getWebDashboardEnabled(),
  });
  const save = useMutation({
    mutationFn: (on: boolean) => remoteAccessApi.setWebDashboardEnabled(on),
    onSuccess: (_, on) => queryClient.setQueryData(dashboardKey, on),
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  return (
    <section
      className="space-y-2 rounded-lg border border-border/50 p-4"
      data-setting-id="webDashboard"
    >
      <h4 className="text-sm font-semibold">
        {t("proxy.remote.dashboard.title")}
      </h4>
      <p className="text-xs text-muted-foreground">
        {t("proxy.remote.dashboard.description")}
      </p>
      <label className="flex items-center gap-2 text-sm">
        <Switch
          checked={enabled}
          aria-label={t("proxy.remote.dashboard.enabled")}
          disabled={save.isPending}
          onCheckedChange={(on) => save.mutate(on)}
        />
        {t("proxy.remote.dashboard.enabled")}
      </label>
    </section>
  );
}

function KeyRow({
  record,
  onRevoke,
}: {
  record: ClientKeyRecord;
  onRevoke: (record: ClientKeyRecord) => void;
}) {
  const { t, i18n } = useTranslation();
  const revoked = record.revokedAt !== null;
  const pending = record.pairing && record.lastUsedAt === null;
  return (
    <li
      className="flex flex-wrap items-center gap-2 py-2"
      data-testid={`client-key-${record.id}`}
    >
      <KeyRound className="h-4 w-4 text-muted-foreground" aria-hidden />
      <span className="font-medium">
        {record.id === "legacy" ? t("proxy.remote.keys.legacy") : record.name}
      </span>
      <code className="text-xs text-muted-foreground">{record.keyPrefix}…</code>
      {record.scopes.map((scope) => (
        <Badge key={scope} variant="secondary">
          {scope}
        </Badge>
      ))}
      {record.deviceLabel && (
        <span className="text-xs text-muted-foreground">
          {record.deviceLabel}
        </span>
      )}
      {revoked && (
        <Badge variant="destructive">
          {t("proxy.remote.keys.revokedBadge")}
        </Badge>
      )}
      {pending && !revoked && (
        <Badge variant="outline">{t("proxy.remote.keys.pendingBadge")}</Badge>
      )}
      <span className="ml-auto text-xs text-muted-foreground">
        {record.lastUsedAt !== null
          ? t("proxy.remote.keys.lastUsed", {
              time: formatTime(record.lastUsedAt, i18n.language),
            })
          : t("proxy.remote.keys.neverUsed")}
      </span>
      {!revoked && (
        <Button
          size="sm"
          variant="ghost"
          aria-label={`${t("proxy.remote.keys.revoke")} ${record.name}`}
          onClick={() => onRevoke(record)}
        >
          <Trash2 className="mr-1 h-4 w-4" />
          {t("proxy.remote.keys.revoke")}
        </Button>
      )}
    </li>
  );
}

/** MO-05: named, scoped, revocable keys. */
function ClientKeys() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: keys = [] } = useQuery({
    queryKey: keysKey,
    queryFn: () => remoteAccessApi.listClientKeys(),
  });
  const [name, setName] = useState("");
  const [scopes, setScopes] = useState<ClientKeyScope[]>(["proxy"]);
  const [created, setCreated] = useState<string | null>(null);
  const [toRevoke, setToRevoke] = useState<ClientKeyRecord | null>(null);
  const refresh = () => queryClient.invalidateQueries({ queryKey: keysKey });

  const create = useMutation({
    mutationFn: () => remoteAccessApi.createClientKey(name.trim(), scopes),
    onSuccess: (result) => {
      setCreated(result.key);
      setName("");
      void refresh();
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  const revoke = useMutation({
    mutationFn: (id: string) => remoteAccessApi.revokeClientKey(id),
    onSuccess: () => {
      toast.success(t("proxy.remote.keys.revoked"));
      void refresh();
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const toggleScope = (scope: ClientKeyScope, on: boolean) =>
    setScopes((prev) =>
      on ? [...prev, scope] : prev.filter((s) => s !== scope),
    );

  return (
    <section
      className="space-y-3 rounded-lg border border-border/50 p-4"
      data-setting-id="clientKeys"
    >
      <h4 className="text-sm font-semibold">{t("proxy.remote.keys.title")}</h4>
      <p className="text-xs text-muted-foreground">
        {t("proxy.remote.keys.description")}
      </p>
      <div className="flex flex-wrap items-center gap-3">
        <Input
          className="max-w-xs"
          aria-label={t("proxy.remote.keys.name")}
          placeholder={t("proxy.remote.keys.namePlaceholder")}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        {CLIENT_KEY_SCOPES.map((scope) => (
          <label key={scope} className="flex items-center gap-1 text-sm">
            <Checkbox
              checked={scopes.includes(scope)}
              onCheckedChange={(v) => toggleScope(scope, v === true)}
            />
            {t(`proxy.remote.scopes.${scope}`)}
          </label>
        ))}
        <Button
          size="sm"
          disabled={
            create.isPending || name.trim() === "" || scopes.length === 0
          }
          onClick={() => create.mutate()}
        >
          {t("proxy.remote.keys.create")}
        </Button>
      </div>
      {created && (
        <div
          role="status"
          className="space-y-2 rounded-md border border-amber-500/40 bg-amber-500/10 p-3 text-xs"
        >
          <p>{t("proxy.remote.keys.created")}</p>
          <div className="flex items-center gap-2">
            <code className="flex-1 truncate rounded bg-muted px-2 py-1 font-mono">
              {created}
            </code>
            <Button
              size="sm"
              variant="outline"
              onClick={async () => {
                await copyText(created);
                toast.success(t("proxy.remote.keys.copied"));
              }}
            >
              <Copy className="mr-1 h-4 w-4" />
              {t("proxy.remote.keys.copy")}
            </Button>
          </div>
        </div>
      )}
      {keys.length === 0 ? (
        <p className="text-xs text-muted-foreground">
          {t("proxy.remote.keys.empty")}
        </p>
      ) : (
        <ul className="divide-y divide-border/50 text-sm">
          {keys.map((record) => (
            <KeyRow key={record.id} record={record} onRevoke={setToRevoke} />
          ))}
        </ul>
      )}
      <ConfirmDialog
        isOpen={toRevoke !== null}
        title={t("proxy.remote.keys.revoke")}
        message={t("proxy.remote.keys.confirmRevoke", {
          name: toRevoke?.name ?? "",
        })}
        confirmText={t("proxy.remote.keys.revoke")}
        onConfirm={() => {
          if (toRevoke) revoke.mutate(toRevoke.id);
          setToRevoke(null);
        }}
        onCancel={() => setToRevoke(null)}
      />
    </section>
  );
}

/** MO-06: QR code with the dashboard URL and a fresh pairing key. */
function PairPhone() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [pairing, setPairing] = useState<PairingInfo | null>(null);
  const create = useMutation({
    mutationFn: () => remoteAccessApi.createPairingQr(),
    onSuccess: (info) => {
      setPairing(info);
      void queryClient.invalidateQueries({ queryKey: ["remoteAccess"] });
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  return (
    <section
      className="space-y-3 rounded-lg border border-border/50 p-4"
      data-setting-id="pairPhone"
    >
      <h4 className="text-sm font-semibold">{t("proxy.remote.pair.title")}</h4>
      <p className="text-xs text-muted-foreground">
        {t("proxy.remote.pair.description")}
      </p>
      <Button
        size="sm"
        variant="outline"
        disabled={create.isPending}
        onClick={() => create.mutate()}
      >
        <QrCode className="mr-1 h-4 w-4" />
        {t("proxy.remote.pair.button")}
      </Button>
      {pairing && (
        <div className="flex flex-wrap items-start gap-4">
          <img
            src={svgDataUrl(pairing.svg)}
            alt={t("proxy.remote.pair.qrAlt")}
            className="h-48 w-48 rounded bg-white p-1"
            data-testid="pairing-qr"
          />
          <div className="space-y-2 text-xs text-muted-foreground">
            <p>{t("proxy.remote.pair.hint")}</p>
            <code className="block break-all rounded bg-muted px-2 py-1">
              {pairing.url.split("#")[0]}
            </code>
          </div>
        </div>
      )}
    </section>
  );
}

/** Remote access settings: dashboard, client keys, phone pairing. */
export function RemoteAccessPanel() {
  return (
    <div className="space-y-4">
      <ClientKeys />
      <DashboardToggle />
      <PairPhone />
    </div>
  );
}
