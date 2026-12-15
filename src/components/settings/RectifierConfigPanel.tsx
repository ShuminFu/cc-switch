import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Switch } from "@/components/ui/switch";
import { Label } from "@/components/ui/label";
import { QueryErrorState } from "@/components/common/QueryErrorState";
import {
  settingsApi,
  type RectifierConfig,
  type OptimizerConfig,
} from "@/lib/api/settings";
import { settingsKeys } from "@/lib/query/keys";
import {
  useOptimizerConfigQuery,
  useRectifierConfigQuery,
} from "@/lib/query/queries";

// Shown, disabled, until the saved config loads. Never written.
const PLACEHOLDER_RECTIFIER_CONFIG: RectifierConfig = {
  enabled: true,
  requestThinkingSignature: true,
  requestThinkingBudget: true,
  requestMediaFallback: true,
  requestMediaHeuristic: true,
};
const PLACEHOLDER_OPTIMIZER_CONFIG: OptimizerConfig = {
  enabled: false,
  thinkingOptimizer: true,
  cacheInjection: true,
};

export function RectifierConfigPanel() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const rectifierQuery = useRectifierConfigQuery();
  const optimizerQuery = useOptimizerConfigQuery();
  // Switches stay disabled until their config has loaded, so a failed load
  // can never write the placeholders over the saved settings (CCS-288).
  const rectifierLoaded = rectifierQuery.data !== undefined;
  const optimizerLoaded = optimizerQuery.data !== undefined;
  const config = rectifierQuery.data ?? PLACEHOLDER_RECTIFIER_CONFIG;
  const optimizerConfig = optimizerQuery.data ?? PLACEHOLDER_OPTIMIZER_CONFIG;

  const handleChange = async (updates: Partial<RectifierConfig>) => {
    await queryClient.cancelQueries({ queryKey: settingsKeys.rectifier });
    const previous = queryClient.getQueryData<RectifierConfig>(
      settingsKeys.rectifier,
    );
    if (!previous) return;
    const newConfig = { ...previous, ...updates };
    queryClient.setQueryData(settingsKeys.rectifier, newConfig);
    try {
      await settingsApi.setRectifierConfig(newConfig);
    } catch (e) {
      console.error("Failed to save rectifier config:", e);
      toast.error(String(e));
      queryClient.setQueryData(settingsKeys.rectifier, previous);
      // A change made meanwhile may have been saved: reload what is saved.
      void queryClient.invalidateQueries({ queryKey: settingsKeys.rectifier });
    }
  };

  const handleOptimizerChange = async (updates: Partial<OptimizerConfig>) => {
    await queryClient.cancelQueries({ queryKey: settingsKeys.optimizer });
    const previous = queryClient.getQueryData<OptimizerConfig>(
      settingsKeys.optimizer,
    );
    if (!previous) return;
    const newConfig = { ...previous, ...updates };
    queryClient.setQueryData(settingsKeys.optimizer, newConfig);
    try {
      await settingsApi.setOptimizerConfig(newConfig);
    } catch (e) {
      console.error("Failed to save optimizer config:", e);
      toast.error(String(e));
      queryClient.setQueryData(settingsKeys.optimizer, previous);
      // A change made meanwhile may have been saved: reload what is saved.
      void queryClient.invalidateQueries({ queryKey: settingsKeys.optimizer });
    }
  };

  // Nothing until both loads have finished once; a retry keeps the panel.
  if (!rectifierQuery.isFetched || !optimizerQuery.isFetched) return null;

  return (
    <div className="space-y-6">
      {rectifierQuery.isError && !rectifierLoaded && (
        <QueryErrorState
          title={t("settings.advanced.rectifier.loadFailed")}
          error={rectifierQuery.error}
          retrying={rectifierQuery.isFetching}
          onRetry={() => void rectifierQuery.refetch()}
        />
      )}
      <div className="flex items-center justify-between">
        <div className="space-y-0.5">
          <Label>{t("settings.advanced.rectifier.enabled")}</Label>
          <p className="text-xs text-muted-foreground">
            {t("settings.advanced.rectifier.enabledDescription")}
          </p>
        </div>
        <Switch
          checked={config.enabled}
          disabled={!rectifierLoaded}
          onCheckedChange={(checked) => handleChange({ enabled: checked })}
        />
      </div>

      <div className="space-y-4">
        <h4 className="text-sm font-medium text-muted-foreground">
          {t("settings.advanced.rectifier.requestGroup")}
        </h4>
        <div className="flex items-center justify-between pl-4">
          <div className="space-y-0.5">
            <Label>{t("settings.advanced.rectifier.thinkingSignature")}</Label>
            <p className="text-xs text-muted-foreground">
              {t("settings.advanced.rectifier.thinkingSignatureDescription")}
            </p>
          </div>
          <Switch
            checked={config.requestThinkingSignature}
            disabled={!rectifierLoaded || !config.enabled}
            onCheckedChange={(checked) =>
              handleChange({ requestThinkingSignature: checked })
            }
          />
        </div>
        <div className="flex items-center justify-between pl-4">
          <div className="space-y-0.5">
            <Label>{t("settings.advanced.rectifier.thinkingBudget")}</Label>
            <p className="text-xs text-muted-foreground">
              {t("settings.advanced.rectifier.thinkingBudgetDescription")}
            </p>
          </div>
          <Switch
            checked={config.requestThinkingBudget}
            disabled={!rectifierLoaded || !config.enabled}
            onCheckedChange={(checked) =>
              handleChange({ requestThinkingBudget: checked })
            }
          />
        </div>
        <div className="flex items-center justify-between pl-4">
          <div className="space-y-0.5">
            <Label>{t("settings.advanced.rectifier.mediaFallback")}</Label>
            <p className="text-xs text-muted-foreground">
              {t("settings.advanced.rectifier.mediaFallbackDescription")}
            </p>
          </div>
          <Switch
            checked={config.requestMediaFallback}
            disabled={!rectifierLoaded || !config.enabled}
            onCheckedChange={(checked) =>
              handleChange({ requestMediaFallback: checked })
            }
          />
        </div>
        <div className="flex items-center justify-between pl-8">
          <div className="space-y-0.5">
            <Label>{t("settings.advanced.rectifier.mediaHeuristic")}</Label>
            <p className="text-xs text-muted-foreground">
              {t("settings.advanced.rectifier.mediaHeuristicDescription")}
            </p>
          </div>
          <Switch
            checked={config.requestMediaHeuristic}
            disabled={
              !rectifierLoaded ||
              !config.enabled ||
              !config.requestMediaFallback
            }
            onCheckedChange={(checked) =>
              handleChange({ requestMediaHeuristic: checked })
            }
          />
        </div>
      </div>

      <div className="border-t pt-6 mt-6">
        <div className="space-y-1 mb-4">
          <h3 className="text-sm font-medium">
            {t("settings.advanced.optimizer.title")}
          </h3>
          <p className="text-xs text-muted-foreground">
            {t("settings.advanced.optimizer.description")}
          </p>
        </div>
        {optimizerQuery.isError && !optimizerLoaded && (
          <QueryErrorState
            title={t("settings.advanced.optimizer.loadFailed")}
            error={optimizerQuery.error}
            retrying={optimizerQuery.isFetching}
            onRetry={() => void optimizerQuery.refetch()}
            className="mb-4"
          />
        )}

        <div className="space-y-4">
          <div className="flex items-center justify-between">
            <div className="space-y-0.5">
              <Label>{t("settings.advanced.optimizer.enabled")}</Label>
            </div>
            <Switch
              checked={optimizerConfig.enabled}
              disabled={!optimizerLoaded}
              onCheckedChange={(checked) =>
                handleOptimizerChange({ enabled: checked })
              }
            />
          </div>

          <div className="space-y-4 pl-4">
            <div className="flex items-center justify-between">
              <div className="space-y-0.5">
                <Label>
                  {t("settings.advanced.optimizer.thinkingOptimizer")}
                </Label>
                <p className="text-xs text-muted-foreground">
                  {t(
                    "settings.advanced.optimizer.thinkingOptimizerDescription",
                  )}
                </p>
              </div>
              <Switch
                checked={optimizerConfig.thinkingOptimizer}
                disabled={!optimizerLoaded || !optimizerConfig.enabled}
                onCheckedChange={(checked) =>
                  handleOptimizerChange({ thinkingOptimizer: checked })
                }
              />
            </div>

            <div className="flex items-center justify-between">
              <div className="space-y-0.5">
                <Label>{t("settings.advanced.optimizer.cacheInjection")}</Label>
                <p className="text-xs text-muted-foreground">
                  {t("settings.advanced.optimizer.cacheInjectionDescription")}
                </p>
              </div>
              <Switch
                checked={optimizerConfig.cacheInjection}
                disabled={!optimizerLoaded || !optimizerConfig.enabled}
                onCheckedChange={(checked) =>
                  handleOptimizerChange({ cacheInjection: checked })
                }
              />
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
