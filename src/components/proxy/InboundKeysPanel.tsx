/**
 * Inbound API keys (CCS-711): create, enable/disable, rotate and delete the
 * keys clients use to call the local routing server, with per-key usage,
 * budgets, model allowlists, rate limits, expiry and app scoping
 * (CCS-1308). A key is required for callers on other machines once the
 * server listens on a network address. Also rotates the Claude Desktop
 * gateway token (CCS-910). Loaded lazily from the proxy settings tab.
 */
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Copy, KeyRound, RotateCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { inboundKeysApi } from "@/lib/api/inboundKeys";
import { copyText } from "@/lib/clipboard";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";
import type { InboundKeyInput, InboundKeyView } from "@/types/proxy";
import { InboundKeyRow } from "./InboundKeyRow";

/** Parses an optional USD budget; `undefined` = no limit, `null` = invalid. */
export function parseBudget(raw: string): number | undefined | null {
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  const value = Number(trimmed);
  return Number.isFinite(value) && value > 0 ? value : null;
}

/** Parses an optional positive whole number; `null` = invalid. */
export function parseLimit(raw: string): number | undefined | null {
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  const value = Number(trimmed);
  return Number.isInteger(value) && value > 0 ? value : null;
}

/** A `YYYY-MM-DD` date as the unix second at the end of that local day. */
export function parseExpiry(raw: string): number | undefined | null {
  if (!raw) return undefined;
  const at = new Date(`${raw}T23:59:59`).getTime();
  return Number.isFinite(at) ? Math.floor(at / 1000) : null;
}

/** Comma / newline separated model patterns. */
export function parseModels(raw: string): string[] {
  return raw
    .split(/[,\n]/)
    .map((m) => m.trim())
    .filter(Boolean);
}

/** Apps whose proxy routes a key can be limited to (backend PROXY_APPS). */
export const KEY_APPS = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
] as const;

/** Grace period of the previous secret after a rotation. */
const ROTATION_GRACE_MINUTES = 60;

/** The fields of a key as an update input (keeps everything but `enabled`). */
function inputOf(view: InboundKeyView, enabled: boolean) {
  const { key } = view;
  return {
    name: key.name,
    dailyBudgetUsd: key.dailyBudgetUsd,
    monthlyBudgetUsd: key.monthlyBudgetUsd,
    allowedModels: key.allowedModels,
    rpm: key.rpm,
    tpm: key.tpm,
    maxConcurrency: key.maxConcurrency,
    expiresAt: key.expiresAt,
    allowedApps: key.allowedApps,
    enabled,
  };
}

export default function InboundKeysPanel() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: keys = [] } = useQuery({
    queryKey: queryKeys.proxy.inboundKeys,
    queryFn: inboundKeysApi.list,
  });
  const invalidate = () =>
    queryClient.invalidateQueries({ queryKey: queryKeys.proxy.inboundKeys });

  const [name, setName] = useState("");
  const [daily, setDaily] = useState("");
  const [monthly, setMonthly] = useState("");
  const [models, setModels] = useState("");
  const [rpm, setRpm] = useState("");
  const [tpm, setTpm] = useState("");
  const [concurrency, setConcurrency] = useState("");
  const [expires, setExpires] = useState("");
  const [apps, setApps] = useState<string[]>([]);
  const [secret, setSecret] = useState<string | null>(null);
  const [pendingDelete, setPendingDelete] = useState<InboundKeyView | null>(
    null,
  );
  const [pendingRotate, setPendingRotate] = useState<InboundKeyView | null>(
    null,
  );
  const [confirmGateway, setConfirmGateway] = useState(false);

  const onError = (error: unknown) =>
    toast.error(extractErrorMessage(error) || t("common.unknown"));

  const resetForm = () => {
    setName("");
    setDaily("");
    setMonthly("");
    setModels("");
    setRpm("");
    setTpm("");
    setConcurrency("");
    setExpires("");
    setApps([]);
  };

  const create = useAppMutation({
    mutationFn: inboundKeysApi.create,
    onSuccess: (created) => {
      setSecret(created.secret);
      resetForm();
      void invalidate();
    },
    onError,
  });
  const update = useAppMutation({
    mutationFn: ({
      view,
      enabled,
    }: {
      view: InboundKeyView;
      enabled: boolean;
    }) => inboundKeysApi.update(view.key.id, inputOf(view, enabled)),
    onSuccess: () => void invalidate(),
    onError,
  });
  const rotate = useAppMutation({
    mutationFn: ({ id, graceMinutes }: { id: string; graceMinutes: number }) =>
      inboundKeysApi.rotate(id, graceMinutes),
    onSuccess: (created) => {
      setSecret(created.secret);
      void invalidate();
    },
    onError,
  });
  const remove = useAppMutation({
    mutationFn: inboundKeysApi.remove,
    onSuccess: () => void invalidate(),
    onError,
  });
  const rotateGateway = useAppMutation({
    mutationFn: inboundKeysApi.rotateGatewayToken,
    onSuccess: (rewritten) =>
      toast.success(
        rewritten
          ? t("proxy.inboundKeys.gatewayRotatedApplied")
          : t("proxy.inboundKeys.gatewayRotated"),
      ),
    onError,
  });

  const dailyBudget = parseBudget(daily);
  const monthlyBudget = parseBudget(monthly);
  const rpmLimit = parseLimit(rpm);
  const tpmLimit = parseLimit(tpm);
  const concurrencyLimit = parseLimit(concurrency);
  const expiresAt = parseExpiry(expires);
  const invalid =
    !name.trim() ||
    [
      dailyBudget,
      monthlyBudget,
      rpmLimit,
      tpmLimit,
      concurrencyLimit,
      expiresAt,
    ].includes(null);

  const submit = () => {
    if (invalid) return;
    const input: InboundKeyInput = {
      name: name.trim(),
      dailyBudgetUsd: dailyBudget ?? undefined,
      monthlyBudgetUsd: monthlyBudget ?? undefined,
      allowedModels: parseModels(models),
      rpm: rpmLimit ?? undefined,
      tpm: tpmLimit ?? undefined,
      maxConcurrency: concurrencyLimit ?? undefined,
      expiresAt: expiresAt ?? undefined,
      allowedApps: apps,
    };
    create.mutate(input);
  };

  const toggleApp = (app: string) =>
    setApps((current) =>
      current.includes(app)
        ? current.filter((a) => a !== app)
        : [...current, app],
    );

  const nowSeconds = Math.floor(Date.now() / 1000);

  return (
    <div className="space-y-4">
      <p className="text-xs text-muted-foreground">
        {t("proxy.inboundKeys.hint")}
      </p>

      {secret && (
        <div
          role="status"
          className="space-y-2 rounded-lg border border-amber-500/30 bg-amber-500/10 p-3"
        >
          <p className="text-sm font-medium">
            {t("proxy.inboundKeys.createdOnce")}
          </p>
          <div className="flex items-center gap-2">
            <code className="flex-1 break-all rounded bg-background px-2 py-1 font-mono text-xs">
              {secret}
            </code>
            <Button
              variant="outline"
              size="sm"
              onClick={() => {
                copyText(secret)
                  .then(() => toast.success(t("proxy.inboundKeys.copied")))
                  .catch(onError);
              }}
            >
              <Copy className="mr-1 h-3.5 w-3.5" />
              {t("proxy.inboundKeys.copy")}
            </Button>
          </div>
        </div>
      )}

      <div className="grid gap-2 rounded-lg border border-border p-3 md:grid-cols-2">
        <Input
          aria-label={t("proxy.inboundKeys.name")}
          placeholder={t("proxy.inboundKeys.name")}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <Input
          aria-label={t("proxy.inboundKeys.models")}
          placeholder={t("proxy.inboundKeys.models")}
          value={models}
          onChange={(e) => setModels(e.target.value)}
        />
        <Input
          aria-label={t("proxy.inboundKeys.dailyBudget")}
          placeholder={t("proxy.inboundKeys.dailyBudget")}
          inputMode="decimal"
          aria-invalid={dailyBudget === null}
          value={daily}
          onChange={(e) => setDaily(e.target.value)}
        />
        <Input
          aria-label={t("proxy.inboundKeys.monthlyBudget")}
          placeholder={t("proxy.inboundKeys.monthlyBudget")}
          inputMode="decimal"
          aria-invalid={monthlyBudget === null}
          value={monthly}
          onChange={(e) => setMonthly(e.target.value)}
        />
        <Input
          aria-label={t("proxy.inboundKeys.rpm")}
          placeholder={t("proxy.inboundKeys.rpm")}
          inputMode="numeric"
          aria-invalid={rpmLimit === null}
          value={rpm}
          onChange={(e) => setRpm(e.target.value)}
        />
        <Input
          aria-label={t("proxy.inboundKeys.tpm")}
          placeholder={t("proxy.inboundKeys.tpm")}
          inputMode="numeric"
          aria-invalid={tpmLimit === null}
          value={tpm}
          onChange={(e) => setTpm(e.target.value)}
        />
        <Input
          aria-label={t("proxy.inboundKeys.concurrency")}
          placeholder={t("proxy.inboundKeys.concurrency")}
          inputMode="numeric"
          aria-invalid={concurrencyLimit === null}
          value={concurrency}
          onChange={(e) => setConcurrency(e.target.value)}
        />
        <label className="flex items-center gap-2 text-xs text-muted-foreground">
          <span className="shrink-0">{t("proxy.inboundKeys.expires")}</span>
          <Input
            type="date"
            aria-label={t("proxy.inboundKeys.expires")}
            value={expires}
            onChange={(e) => setExpires(e.target.value)}
          />
        </label>
        <div className="flex flex-wrap items-center gap-1.5 md:col-span-2">
          <span className="text-xs text-muted-foreground">
            {t("proxy.inboundKeys.apps")}
          </span>
          {KEY_APPS.map((app) => (
            <Button
              key={app}
              type="button"
              size="sm"
              variant={apps.includes(app) ? "default" : "outline"}
              aria-pressed={apps.includes(app)}
              className="h-7 font-mono text-xs"
              onClick={() => toggleApp(app)}
            >
              {app}
            </Button>
          ))}
        </div>
        <div className="md:col-span-2">
          <Button
            size="sm"
            disabled={invalid || create.isPending}
            onClick={submit}
          >
            <KeyRound className="mr-1 h-3.5 w-3.5" />
            {t("proxy.inboundKeys.create")}
          </Button>
        </div>
      </div>

      {keys.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {t("proxy.inboundKeys.empty")}
        </p>
      ) : (
        <ul className="space-y-2">
          {keys.map((view) => (
            <InboundKeyRow
              key={view.key.id}
              view={view}
              nowSeconds={nowSeconds}
              onToggle={(enabled) => update.mutate({ view, enabled })}
              onRotate={() => setPendingRotate(view)}
              onDelete={() => setPendingDelete(view)}
            />
          ))}
        </ul>
      )}

      <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border p-3">
        <div className="min-w-0 space-y-1">
          <p className="text-sm font-medium">
            {t("proxy.inboundKeys.gatewayTitle")}
          </p>
          <p className="text-xs text-muted-foreground">
            {t("proxy.inboundKeys.gatewayHint")}
          </p>
        </div>
        <Button
          variant="outline"
          size="sm"
          disabled={rotateGateway.isPending}
          onClick={() => setConfirmGateway(true)}
        >
          <RotateCw className="mr-1 h-3.5 w-3.5" />
          {t("proxy.inboundKeys.gatewayRotate")}
        </Button>
      </div>

      <ConfirmDialog
        isOpen={pendingDelete !== null}
        variant="destructive"
        title={t("proxy.inboundKeys.deleteTitle")}
        message={t("proxy.inboundKeys.deleteMessage", {
          name: pendingDelete?.key.name ?? "",
        })}
        confirmText={t("common.delete")}
        onConfirm={() => {
          if (pendingDelete) remove.mutate(pendingDelete.key.id);
          setPendingDelete(null);
        }}
        onCancel={() => setPendingDelete(null)}
      />
      <ConfirmDialog
        isOpen={pendingRotate !== null}
        variant="info"
        title={t("proxy.inboundKeys.rotateTitle")}
        message={t("proxy.inboundKeys.rotateMessage", {
          name: pendingRotate?.key.name ?? "",
        })}
        confirmText={t("proxy.inboundKeys.rotateConfirm")}
        checkboxLabel={t("proxy.inboundKeys.rotateGrace")}
        checkboxDefaultChecked
        onConfirm={(keepOld) => {
          if (pendingRotate) {
            rotate.mutate({
              id: pendingRotate.key.id,
              graceMinutes: keepOld ? ROTATION_GRACE_MINUTES : 0,
            });
          }
          setPendingRotate(null);
        }}
        onCancel={() => setPendingRotate(null)}
      />
      <ConfirmDialog
        isOpen={confirmGateway}
        variant="info"
        title={t("proxy.inboundKeys.gatewayTitle")}
        message={t("proxy.inboundKeys.gatewayConfirm")}
        confirmText={t("proxy.inboundKeys.gatewayRotate")}
        onConfirm={() => {
          rotateGateway.mutate();
          setConfirmGateway(false);
        }}
        onCancel={() => setConfirmGateway(false)}
      />
    </div>
  );
}
