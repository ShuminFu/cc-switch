import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Switch } from "@/components/ui/switch";
import { Label } from "@/components/ui/label";
import { Input } from "@/components/ui/input";
import { settingsApi, type CopilotOptimizerConfig } from "@/lib/api/settings";
import { extractErrorMessage } from "@/utils/errorUtils";
import { logger } from "@/lib/log";

type BoolKey = Exclude<keyof CopilotOptimizerConfig, "warmupModel">;

const TOGGLES: BoolKey[] = [
  "requestClassification",
  "toolResultMerging",
  "compactDetection",
  "deterministicRequestId",
  "subagentDetection",
  "warmupDowngrade",
  "stripThinking",
];

/**
 * FEAT-06: settings UI for the GitHub Copilot request optimizer, which was
 * previously only configurable through backend defaults.
 */
export function CopilotOptimizerPanel() {
  const { t } = useTranslation();
  const [config, setConfig] = useState<CopilotOptimizerConfig | null>(null);

  useEffect(() => {
    settingsApi
      .getCopilotOptimizerConfig()
      .then(setConfig)
      .catch((e) =>
        logger.error("Failed to load copilot optimizer config:", e),
      );
  }, []);

  const save = async (updates: Partial<CopilotOptimizerConfig>) => {
    if (!config) return;
    const previous = config;
    const next = { ...config, ...updates };
    setConfig(next);
    try {
      await settingsApi.setCopilotOptimizerConfig(next);
    } catch (e) {
      toast.error(extractErrorMessage(e));
      setConfig(previous);
    }
  };

  if (!config) return null;

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div className="space-y-0.5">
          <Label>{t("settings.copilotOptimizer.enabled")}</Label>
          <p className="text-xs text-muted-foreground">
            {t("settings.copilotOptimizer.enabledDescription")}
          </p>
        </div>
        <Switch
          aria-label={t("settings.copilotOptimizer.enabled")}
          checked={config.enabled}
          onCheckedChange={(checked) => void save({ enabled: checked })}
        />
      </div>
      <div className="space-y-3 pl-4 border-l border-border/60">
        {TOGGLES.map((key) => (
          <div key={key} className="flex items-center justify-between gap-4">
            <div className="space-y-0.5">
              <Label>{t(`settings.copilotOptimizer.${key}`)}</Label>
              <p className="text-xs text-muted-foreground">
                {t(`settings.copilotOptimizer.${key}Description`)}
              </p>
            </div>
            <Switch
              aria-label={t(`settings.copilotOptimizer.${key}`)}
              checked={config[key]}
              disabled={!config.enabled}
              onCheckedChange={(checked) => void save({ [key]: checked })}
            />
          </div>
        ))}
        <div className="space-y-1">
          <Label htmlFor="copilot-warmup-model">
            {t("settings.copilotOptimizer.warmupModel")}
          </Label>
          <Input
            id="copilot-warmup-model"
            defaultValue={config.warmupModel}
            disabled={!config.enabled || !config.warmupDowngrade}
            onBlur={(e) => {
              const value = e.target.value.trim();
              if (value && value !== config.warmupModel) {
                void save({ warmupModel: value });
              }
            }}
          />
        </div>
      </div>
    </div>
  );
}
