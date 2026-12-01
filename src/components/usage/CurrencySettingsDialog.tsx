import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Coins, Loader2, RefreshCw, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { useProvidersQuery } from "@/lib/query/queries";
import {
  useFxConfig,
  useRefreshFxRates,
  useSaveFxConfig,
} from "@/lib/query/usageInsights";
import { BASE_CURRENCY, CURRENCY_OPTIONS, type FxConfig } from "@/lib/fx";
import { KNOWN_APP_TYPES, type AppType } from "@/types/usage";
import { extractErrorMessage } from "@/utils/errorUtils";

const EMPTY: FxConfig = {
  displayCurrency: BASE_CURRENCY,
  rates: {},
  providerCurrencies: {},
  rateSource: null,
  ratesUpdatedAt: null,
};

/** Rate inputs are edited as text, saved as numbers. */
type RateDraft = Record<string, string>;

function toDraft(rates: FxConfig["rates"]): RateDraft {
  return Object.fromEntries(
    Object.entries(rates ?? {}).map(([k, v]) => [k, String(v)]),
  );
}

/**
 * Display currency, exchange rates and per-provider billing currency
 * (USE-F5). Nothing here rewrites stored USD costs.
 */
export function CurrencySettingsDialog() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const { data } = useFxConfig();
  const save = useSaveFxConfig();
  const refresh = useRefreshFxRates();
  const current = data ?? EMPTY;

  const [display, setDisplay] = useState(current.displayCurrency);
  const [rates, setRates] = useState<RateDraft>(toDraft(current.rates));
  const [providerCurrencies, setProviderCurrencies] = useState(
    current.providerCurrencies ?? {},
  );
  const [app, setApp] = useState<AppType>("claude");
  const [providerId, setProviderId] = useState<string>("");
  const [billing, setBilling] = useState<string>("CNY");
  const { data: providersData } = useProvidersQuery(app);

  // Reset the draft whenever the dialog opens or the saved config changes
  useEffect(() => {
    if (!open) return;
    setDisplay(current.displayCurrency);
    setRates(toDraft(current.rates));
    setProviderCurrencies(current.providerCurrencies ?? {});
  }, [open, current]);

  const codesInUse = Array.from(
    new Set([
      display,
      ...Object.keys(rates),
      ...Object.values(providerCurrencies),
    ]),
  )
    .filter((c): c is string => !!c && c !== BASE_CURRENCY)
    .sort();

  const parseDraft = (): FxConfig | null => {
    const parsed: Record<string, number> = {};
    for (const code of codesInUse) {
      const raw = rates[code]?.trim();
      if (!raw) continue;
      const value = Number(raw);
      if (!Number.isFinite(value) || value <= 0) {
        toast.error(t("usageInsights.fx.invalidRate", { code }));
        return null;
      }
      parsed[code] = value;
    }
    return {
      ...current,
      displayCurrency: display,
      rates: parsed,
      providerCurrencies,
    };
  };

  const onSave = async () => {
    const next = parseDraft();
    if (!next) return;
    try {
      await save.mutateAsync(next);
      toast.success(t("usageInsights.fx.saved"));
      setOpen(false);
    } catch (error) {
      toast.error(extractErrorMessage(error) || t("usageInsights.fx.failed"));
    }
  };

  const onRefresh = async () => {
    // Persist the draft first so the fetched table knows which codes matter
    const next = parseDraft();
    if (!next) return;
    try {
      await save.mutateAsync(next);
      const fetched = await refresh.mutateAsync();
      setRates(toDraft(fetched.rates));
      toast.success(t("usageInsights.fx.refreshed"));
    } catch (error) {
      toast.error(
        t("usageInsights.fx.refreshFailed", {
          error: extractErrorMessage(error),
        }),
      );
    }
  };

  const providers = Object.values(providersData?.providers ?? {});
  const addProviderCurrency = () => {
    if (!providerId) return;
    setProviderCurrencies((prev) => ({
      ...prev,
      [`${app}:${providerId}`]: billing,
    }));
  };
  const providerName = (key: string) => {
    const [keyApp, ...rest] = key.split(":");
    const id = rest.join(":");
    const name =
      keyApp === app ? providersData?.providers?.[id]?.name : undefined;
    return `${t(`usage.appFilter.${keyApp}`, keyApp)} · ${name ?? id}`;
  };

  const updatedAt = current.ratesUpdatedAt
    ? new Date(current.ratesUpdatedAt * 1000).toLocaleString()
    : null;

  return (
    <>
      <Button
        type="button"
        variant="outline"
        size="sm"
        className="h-9 gap-1.5 text-xs"
        onClick={() => setOpen(true)}
        title={t("usageInsights.fx.button")}
      >
        <Coins className="h-3.5 w-3.5" />
        {current.displayCurrency}
      </Button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="max-w-lg">
          <DialogHeader>
            <DialogTitle>{t("usageInsights.fx.title")}</DialogTitle>
            <DialogDescription>
              {t("usageInsights.fx.description")}
            </DialogDescription>
          </DialogHeader>

          <div className="space-y-5 py-2">
            <div className="space-y-1.5">
              <Label className="text-xs">
                {t("usageInsights.fx.displayCurrency")}
              </Label>
              <Select value={display} onValueChange={setDisplay}>
                <SelectTrigger
                  className="h-9 w-[160px]"
                  aria-label={t("usageInsights.fx.displayCurrency")}
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {CURRENCY_OPTIONS.map((c) => (
                    <SelectItem key={c} value={c}>
                      {c}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>

            {codesInUse.length > 0 && (
              <div className="space-y-2">
                <div className="flex items-center justify-between">
                  <Label className="text-xs">
                    {t("usageInsights.fx.rates")}
                  </Label>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-7 gap-1 text-xs"
                    onClick={onRefresh}
                    disabled={refresh.isPending || save.isPending}
                  >
                    {refresh.isPending ? (
                      <Loader2 className="h-3 w-3 animate-spin" />
                    ) : (
                      <RefreshCw className="h-3 w-3" />
                    )}
                    {t("usageInsights.fx.fetch")}
                  </Button>
                </div>
                {codesInUse.map((code) => (
                  <div key={code} className="flex items-center gap-2 text-xs">
                    <span className="w-20 text-muted-foreground">1 USD =</span>
                    <Input
                      className="h-8 w-32"
                      inputMode="decimal"
                      aria-label={t("usageInsights.fx.rateFor", { code })}
                      value={rates[code] ?? ""}
                      placeholder="0.00"
                      onChange={(e) =>
                        setRates((prev) => ({
                          ...prev,
                          [code]: e.target.value,
                        }))
                      }
                    />
                    <span className="font-mono">{code}</span>
                  </div>
                ))}
                <p className="text-[11px] text-muted-foreground">
                  {updatedAt
                    ? t("usageInsights.fx.updated", {
                        source:
                          current.rateSource === "manual"
                            ? t("usageInsights.fx.manual")
                            : (current.rateSource ?? ""),
                        time: updatedAt,
                      })
                    : t("usageInsights.fx.noRates")}
                </p>
              </div>
            )}

            <div className="space-y-2">
              <Label className="text-xs">
                {t("usageInsights.fx.providerCurrency")}
              </Label>
              <p className="text-[11px] text-muted-foreground">
                {t("usageInsights.fx.providerCurrencyHint")}
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <Select
                  value={app}
                  onValueChange={(v) => {
                    setApp(v as AppType);
                    setProviderId("");
                  }}
                >
                  <SelectTrigger className="h-8 w-[120px] text-xs">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {KNOWN_APP_TYPES.map((a) => (
                      <SelectItem key={a} value={a}>
                        {t(`usage.appFilter.${a}`)}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                <Select value={providerId} onValueChange={setProviderId}>
                  <SelectTrigger
                    className="h-8 w-[160px] text-xs"
                    aria-label={t("usage.provider")}
                  >
                    <SelectValue placeholder={t("usage.provider")} />
                  </SelectTrigger>
                  <SelectContent>
                    {providers.map((p) => (
                      <SelectItem key={p.id} value={p.id}>
                        {p.name}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                <Select value={billing} onValueChange={setBilling}>
                  <SelectTrigger className="h-8 w-[90px] text-xs">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {CURRENCY_OPTIONS.map((c) => (
                      <SelectItem key={c} value={c}>
                        {c}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="h-8 text-xs"
                  onClick={addProviderCurrency}
                  disabled={!providerId}
                >
                  {t("usageInsights.fx.add")}
                </Button>
              </div>
              {Object.entries(providerCurrencies).map(([key, code]) => (
                <div
                  key={key}
                  className="flex items-center justify-between rounded-md border border-border/40 px-2 py-1 text-xs"
                >
                  <span className="truncate">{providerName(key)}</span>
                  <span className="flex items-center gap-2">
                    <span className="font-mono">{code}</span>
                    <button
                      type="button"
                      aria-label={t("usageInsights.fx.remove")}
                      className="text-muted-foreground hover:text-foreground"
                      onClick={() =>
                        setProviderCurrencies((prev) => {
                          const next = { ...prev };
                          delete next[key];
                          return next;
                        })
                      }
                    >
                      <Trash2 className="h-3 w-3" />
                    </button>
                  </span>
                </div>
              ))}
            </div>
          </div>

          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => setOpen(false)}
            >
              {t("common.cancel")}
            </Button>
            <Button type="button" onClick={onSave} disabled={save.isPending}>
              {t("common.save")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
