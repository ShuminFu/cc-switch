import { useTranslation } from "react-i18next";
import { useState, useEffect } from "react";
import { ChevronDown, ChevronRight, Coins } from "lucide-react";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";
export type PricingModelSourceOption = "inherit" | "request" | "response";

interface ProviderPricingConfig {
  enabled: boolean;
  costMultiplier?: string;
  limitDailyUsd?: string;
  limitMonthlyUsd?: string;
  pricingModelSource: PricingModelSourceOption;
}

interface ProviderAdvancedConfigProps {
  pricingConfig: ProviderPricingConfig;
  onPricingConfigChange: (config: ProviderPricingConfig) => void;
}

export function ProviderAdvancedConfig({
  pricingConfig,
  onPricingConfigChange,
}: ProviderAdvancedConfigProps) {
  const { t } = useTranslation();
  const [isPricingConfigOpen, setIsPricingConfigOpen] = useState(
    pricingConfig.enabled,
  );

  useEffect(() => {
    setIsPricingConfigOpen(pricingConfig.enabled);
  }, [pricingConfig.enabled]);

  return (
    <div className="space-y-4">
      {/* 计费配置 */}
      <div className="rounded-lg border border-border/50 bg-muted/20">
        {/* QA-01 / A11Y: the switch is a sibling of the toggle buttons, not nested in one */}
        <div className="flex w-full items-center hover:bg-muted/30 transition-colors">
          <button
            type="button"
            aria-expanded={isPricingConfigOpen}
            className="flex flex-1 items-center gap-3 p-4 text-left"
            onClick={() => setIsPricingConfigOpen(!isPricingConfigOpen)}
          >
            <Coins className="h-4 w-4 text-muted-foreground" />
            <span className="font-medium">
              {t("providerAdvanced.pricingConfig")}
            </span>
          </button>
          <div className="flex items-center gap-2">
            <Label
              htmlFor="pricing-config-enabled"
              className="text-sm text-muted-foreground"
            >
              {t("providerAdvanced.useCustomPricing")}
            </Label>
            <Switch
              id="pricing-config-enabled"
              checked={pricingConfig.enabled}
              onCheckedChange={(checked) => {
                onPricingConfigChange({ ...pricingConfig, enabled: checked });
                if (checked) setIsPricingConfigOpen(true);
              }}
            />
          </div>
          <button
            type="button"
            tabIndex={-1}
            aria-label={t("providerAdvanced.pricingConfig")}
            aria-expanded={isPricingConfigOpen}
            className="p-4 pl-3"
            onClick={() => setIsPricingConfigOpen(!isPricingConfigOpen)}
          >
            {isPricingConfigOpen ? (
              <ChevronDown className="h-4 w-4 text-muted-foreground" />
            ) : (
              <ChevronRight className="h-4 w-4 text-muted-foreground" />
            )}
          </button>
        </div>
        <div
          className={cn(
            "overflow-hidden transition-all duration-200",
            isPricingConfigOpen
              ? "max-h-[800px] opacity-100"
              : "max-h-0 opacity-0",
          )}
        >
          <div className="border-t border-border/50 p-4 space-y-4">
            <p className="text-sm text-muted-foreground">
              {t("providerAdvanced.pricingConfigDesc")}
            </p>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              <div className="space-y-2">
                <Label htmlFor="cost-multiplier">
                  {t("providerAdvanced.costMultiplier")}
                </Label>
                <Input
                  id="cost-multiplier"
                  type="number"
                  step="0.01"
                  min="0"
                  inputMode="decimal"
                  value={pricingConfig.costMultiplier || ""}
                  onChange={(e) =>
                    onPricingConfigChange({
                      ...pricingConfig,
                      costMultiplier: e.target.value || undefined,
                    })
                  }
                  placeholder={t("providerAdvanced.costMultiplierPlaceholder")}
                  disabled={!pricingConfig.enabled}
                />
                <p className="text-xs text-muted-foreground">
                  {t("providerAdvanced.costMultiplierHint")}
                </p>
              </div>
              <div className="space-y-2">
                <Label htmlFor="pricing-model-source">
                  {t("providerAdvanced.pricingModelSourceLabel")}
                </Label>
                <Select
                  value={pricingConfig.pricingModelSource}
                  onValueChange={(value) =>
                    onPricingConfigChange({
                      ...pricingConfig,
                      pricingModelSource: value as PricingModelSourceOption,
                    })
                  }
                  disabled={!pricingConfig.enabled}
                >
                  <SelectTrigger id="pricing-model-source">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="inherit">
                      {t("providerAdvanced.pricingModelSourceInherit")}
                    </SelectItem>
                    <SelectItem value="request">
                      {t("providerAdvanced.pricingModelSourceRequest")}
                    </SelectItem>
                    <SelectItem value="response">
                      {t("providerAdvanced.pricingModelSourceResponse")}
                    </SelectItem>
                  </SelectContent>
                </Select>
                <p className="text-xs text-muted-foreground">
                  {t("providerAdvanced.pricingModelSourceHint")}
                </p>
              </div>
              {(
                [
                  ["limitDailyUsd", "spend-limit-daily", "spendLimitDaily"],
                  [
                    "limitMonthlyUsd",
                    "spend-limit-monthly",
                    "spendLimitMonthly",
                  ],
                ] as const
              ).map(([field, id, labelKey]) => (
                <div className="space-y-2" key={field}>
                  <Label htmlFor={id}>
                    {t(`providerAdvanced.${labelKey}`)}
                  </Label>
                  <Input
                    id={id}
                    type="number"
                    step="0.01"
                    min="0"
                    inputMode="decimal"
                    value={pricingConfig[field] || ""}
                    onChange={(e) =>
                      onPricingConfigChange({
                        ...pricingConfig,
                        [field]: e.target.value || undefined,
                      })
                    }
                    placeholder={t("providerAdvanced.spendLimitPlaceholder")}
                    disabled={!pricingConfig.enabled}
                  />
                </div>
              ))}
            </div>
            <p className="text-xs text-muted-foreground">
              {t("providerAdvanced.spendLimitHint")}
            </p>
          </div>
        </div>
      </div>
    </div>
  );
}
