import type { AppId } from "@/lib/api/types";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { BalanceAction, BalanceThreshold } from "@/types/routing";
import { appPolicy, useRoutingPolicy } from "./usePolicy";

/** Editable form of one provider's threshold (the amount keeps raw text). */
interface ThresholdDraft {
  minBalance: string;
  action: BalanceAction;
}

const EMPTY_DRAFT: ThresholdDraft = { minBalance: "", action: "demote" };

/** The stored threshold of a draft, or null when it sets none. */
export function draftToThreshold(
  draft: ThresholdDraft,
): BalanceThreshold | null {
  const text = draft.minBalance.trim();
  const amount = Number(text);
  if (text === "" || !Number.isFinite(amount) || amount <= 0) return null;
  return { minBalance: amount, action: draft.action };
}

/**
 * "Balance below X → demote or block" per provider (CCS-1307). The proxy
 * polls prepaid balances of providers whose usage query is a balance
 * template; one under its threshold is tried last (demote) or not used
 * (block) until it is topped up.
 */
export function BalanceThresholdsPanel({
  appType,
  providers,
}: {
  appType: AppId;
  providers: { id: string; name: string }[];
}) {
  const { t } = useTranslation();
  const { policy, saveApp, isSaving } = useRoutingPolicy();
  const [drafts, setDrafts] = useState<Record<string, ThresholdDraft>>({});

  useEffect(() => {
    const stored = appPolicy(policy, appType).balanceThresholds ?? {};
    setDrafts(
      Object.fromEntries(
        Object.entries(stored).map(([id, threshold]) => [
          id,
          {
            minBalance: String(threshold.minBalance),
            action: threshold.action ?? "demote",
          },
        ]),
      ),
    );
  }, [policy, appType]);

  const update = (id: string, patch: Partial<ThresholdDraft>) =>
    setDrafts((d) => ({ ...d, [id]: { ...(d[id] ?? EMPTY_DRAFT), ...patch } }));

  const onSave = () =>
    void saveApp(appType, (current) => {
      const balanceThresholds: Record<string, BalanceThreshold> = {};
      for (const [id, draft] of Object.entries(drafts)) {
        const threshold = draftToThreshold(draft);
        if (threshold) balanceThresholds[id] = threshold;
      }
      return { ...current, balanceThresholds };
    });

  if (providers.length === 0) {
    return (
      <p className="text-xs text-muted-foreground">
        {t("routing.limits.noProviders")}
      </p>
    );
  }

  return (
    <div className="space-y-2 text-xs">
      <table className="w-full border-collapse">
        <thead className="text-left text-muted-foreground">
          <tr>
            <th className="py-1 pr-2 font-normal">
              {t("routing.balance.provider")}
            </th>
            <th className="py-1 pr-2 font-normal">
              {t("routing.balance.minBalance")}
            </th>
            <th className="py-1 pr-2 font-normal">
              {t("routing.balance.action")}
            </th>
          </tr>
        </thead>
        <tbody>
          {providers.map((p) => {
            const draft = drafts[p.id] ?? EMPTY_DRAFT;
            return (
              <tr key={p.id} className="border-t" data-testid="balance-row">
                <td className="py-1 pr-2">{p.name}</td>
                <td className="py-1 pr-2">
                  <Input
                    className="h-7 w-24 text-xs"
                    inputMode="decimal"
                    aria-label={t("routing.balance.minBalanceFor", {
                      name: p.name,
                    })}
                    placeholder={t("routing.balance.none")}
                    value={draft.minBalance}
                    onChange={(e) =>
                      update(p.id, { minBalance: e.target.value })
                    }
                  />
                </td>
                <td className="py-1 pr-2">
                  <select
                    className="h-7 rounded-md border bg-background px-1 text-xs"
                    aria-label={t("routing.balance.actionFor", {
                      name: p.name,
                    })}
                    value={draft.action}
                    onChange={(e) =>
                      update(p.id, {
                        action: e.target.value as BalanceAction,
                      })
                    }
                  >
                    <option value="demote">
                      {t("routing.balance.demote")}
                    </option>
                    <option value="block">{t("routing.balance.block")}</option>
                  </select>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <p className="text-muted-foreground">{t("routing.balance.hint")}</p>
      <Button size="sm" onClick={onSave} disabled={isSaving}>
        {t("routing.save")}
      </Button>
    </div>
  );
}
