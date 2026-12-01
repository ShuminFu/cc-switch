/**
 * Inbound API keys (CCS-711): create, enable/disable and delete the keys
 * clients use to call the local routing server, with per-key usage, budgets
 * and model allowlists. A key is required for callers on other machines
 * once the server listens on a network address. Loaded lazily from the
 * proxy settings tab.
 */
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Copy, KeyRound, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { inboundKeysApi } from "@/lib/api/inboundKeys";
import { copyText } from "@/lib/clipboard";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";
import type { InboundKeyInput, InboundKeyView } from "@/types/proxy";

/** Parses an optional USD budget; `undefined` = no limit, `null` = invalid. */
export function parseBudget(raw: string): number | undefined | null {
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  const value = Number(trimmed);
  return Number.isFinite(value) && value > 0 ? value : null;
}

/** Comma / newline separated model patterns. */
export function parseModels(raw: string): string[] {
  return raw
    .split(/[,\n]/)
    .map((m) => m.trim())
    .filter(Boolean);
}

const usd = (n: number) => `$${n.toFixed(n >= 1 ? 2 : 4)}`;

function KeyRow({
  view,
  onToggle,
  onDelete,
}: {
  view: InboundKeyView;
  onToggle: (enabled: boolean) => void;
  onDelete: () => void;
}) {
  const { t } = useTranslation();
  const { key, usage } = view;
  const budgets = [
    key.dailyBudgetUsd != null &&
      t("proxy.inboundKeys.dailyBudgetValue", {
        value: usd(key.dailyBudgetUsd),
      }),
    key.monthlyBudgetUsd != null &&
      t("proxy.inboundKeys.monthlyBudgetValue", {
        value: usd(key.monthlyBudgetUsd),
      }),
  ].filter(Boolean);
  return (
    <li
      className="flex flex-wrap items-start justify-between gap-3 rounded-lg border border-border p-3"
      data-testid={`inbound-key-${key.id}`}
    >
      <div className="min-w-0 space-y-1 text-sm">
        <p className="font-medium">
          {key.name}{" "}
          <span className="font-mono text-xs text-muted-foreground">
            {key.keyPrefix}…
          </span>
        </p>
        <p className="text-xs text-muted-foreground">
          {t("proxy.inboundKeys.usageLine", {
            today: usage.requestsToday,
            todayCost: usd(usage.costTodayUsd),
            month: usage.requestsMonth,
            monthCost: usd(usage.costMonthUsd),
          })}
        </p>
        {budgets.length > 0 && (
          <p className="text-xs text-muted-foreground">{budgets.join(" · ")}</p>
        )}
        {key.allowedModels.length > 0 && (
          <p className="text-xs text-muted-foreground">
            {t("proxy.inboundKeys.modelsValue", {
              models: key.allowedModels.join(", "),
            })}
          </p>
        )}
      </div>
      <div className="flex items-center gap-2">
        <Switch
          aria-label={t("proxy.inboundKeys.enabled", { name: key.name })}
          checked={key.enabled}
          onCheckedChange={onToggle}
        />
        <Button
          variant="ghost"
          size="icon"
          aria-label={t("proxy.inboundKeys.delete", { name: key.name })}
          onClick={onDelete}
        >
          <Trash2 className="h-4 w-4" />
        </Button>
      </div>
    </li>
  );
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
  const [secret, setSecret] = useState<string | null>(null);
  const [pendingDelete, setPendingDelete] = useState<InboundKeyView | null>(
    null,
  );

  const onError = (error: unknown) =>
    toast.error(extractErrorMessage(error) || t("common.unknown"));

  const create = useAppMutation({
    mutationFn: inboundKeysApi.create,
    onSuccess: (created) => {
      setSecret(created.secret);
      setName("");
      setDaily("");
      setMonthly("");
      setModels("");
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
    }) =>
      inboundKeysApi.update(view.key.id, {
        name: view.key.name,
        dailyBudgetUsd: view.key.dailyBudgetUsd,
        monthlyBudgetUsd: view.key.monthlyBudgetUsd,
        allowedModels: view.key.allowedModels,
        enabled,
      }),
    onSuccess: () => void invalidate(),
    onError,
  });
  const remove = useAppMutation({
    mutationFn: inboundKeysApi.remove,
    onSuccess: () => void invalidate(),
    onError,
  });

  const dailyBudget = parseBudget(daily);
  const monthlyBudget = parseBudget(monthly);
  const invalid =
    !name.trim() || dailyBudget === null || monthlyBudget === null;

  const submit = () => {
    if (invalid) return;
    const input: InboundKeyInput = {
      name: name.trim(),
      dailyBudgetUsd: dailyBudget ?? undefined,
      monthlyBudgetUsd: monthlyBudget ?? undefined,
      allowedModels: parseModels(models),
    };
    create.mutate(input);
  };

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
            <KeyRow
              key={view.key.id}
              view={view}
              onToggle={(enabled) => update.mutate({ view, enabled })}
              onDelete={() => setPendingDelete(view)}
            />
          ))}
        </ul>
      )}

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
    </div>
  );
}
