import { useTranslation } from "react-i18next";
import { Eye, EyeOff } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { cn } from "@/lib/utils";
import { TEMPLATE_TYPES } from "@/config/constants";
import { CODING_PLAN_PROVIDERS } from "@/config/codingPlanProviders";
import type { Provider, UsageScript } from "@/types";
import type { ProviderCredentials } from "@/utils/providerCredentials";
import { BALANCE_PROVIDERS, TEMPLATE_NAME_KEYS } from "./templates";

interface UsageTemplatePickerProps {
  provider: Provider;
  presets: Record<string, string>;
  isOfficialSubscription: boolean;
  selectedTemplate: string | null;
  onSelectTemplate: (name: string) => void;
  script: UsageScript;
  onChange: (script: UsageScript) => void;
  providerCredentials: ProviderCredentials;
  /** Values `{{apiKey}}` / `{{baseUrl}}` resolve to in custom scripts. */
  effectiveScriptCredentials: ProviderCredentials;
  showSecrets: boolean;
  onToggleShowSecrets: () => void;
}

/** Template buttons plus the hint / options of the selected template. */
export function UsageTemplatePicker({
  provider,
  presets,
  isOfficialSubscription,
  selectedTemplate,
  onSelectTemplate,
  script,
  onChange,
  providerCredentials,
  effectiveScriptCredentials,
  showSecrets: showApiKey,
  onToggleShowSecrets,
}: UsageTemplatePickerProps) {
  const { t } = useTranslation();

  return (
    <>
      <Label className="text-base font-medium">
        {t("usageScript.presetTemplate")}
      </Label>
      <div className="flex gap-2 flex-wrap">
        {Object.keys(presets)
          .filter((name) => {
            const isCopilotProvider =
              provider.meta?.providerType === "github_copilot";
            // Copilot 供应商只显示 copilot 模板
            if (isCopilotProvider) {
              return name === TEMPLATE_TYPES.GITHUB_COPILOT;
            }
            // 官方 CLI/OAuth 供应商只显示官方订阅额度模板
            if (isOfficialSubscription) {
              return name === TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION;
            }
            // 非 Copilot 供应商不显示 copilot 模板
            return (
              name !== TEMPLATE_TYPES.GITHUB_COPILOT &&
              name !== TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION
            );
          })
          .map((name) => {
            const isSelected = selectedTemplate === name;
            return (
              <Button
                key={name}
                type="button"
                variant={isSelected ? "default" : "outline"}
                size="sm"
                className={cn(
                  "rounded-lg border",
                  isSelected
                    ? "shadow-sm"
                    : "bg-background text-muted-foreground hover:bg-accent hover:text-accent-foreground",
                )}
                onClick={() => onSelectTemplate(name)}
              >
                {t(TEMPLATE_NAME_KEYS[name])}
              </Button>
            );
          })}
      </div>

      {/* 自定义模式：变量提示和具体值 */}
      {selectedTemplate === TEMPLATE_TYPES.CUSTOM && (
        <div className="space-y-2 border-t border-border/50 pt-3">
          <h4 className="text-sm font-medium text-foreground">
            {t("usageScript.supportedVariables")}
          </h4>
          <div className="space-y-1 text-xs">
            {/* baseUrl */}
            <div className="flex items-center gap-2 py-1">
              <code className="text-emerald-500 dark:text-emerald-400 font-mono shrink-0">
                {"{{baseUrl}}"}
              </code>
              <span className="text-muted-foreground/50">=</span>
              {effectiveScriptCredentials.baseUrl ? (
                <code className="text-foreground/70 break-all font-mono">
                  {effectiveScriptCredentials.baseUrl}
                </code>
              ) : (
                <span className="text-muted-foreground/50 italic">
                  {t("common.notSet")}
                </span>
              )}
            </div>

            {/* apiKey */}
            <div className="flex items-center gap-2 py-1">
              <code className="text-emerald-500 dark:text-emerald-400 font-mono shrink-0">
                {"{{apiKey}}"}
              </code>
              <span className="text-muted-foreground/50">=</span>
              {effectiveScriptCredentials.apiKey ? (
                <>
                  {showApiKey ? (
                    <code className="text-foreground/70 break-all font-mono">
                      {effectiveScriptCredentials.apiKey}
                    </code>
                  ) : (
                    <code className="text-foreground/70 font-mono">
                      ••••••••
                    </code>
                  )}
                  <button
                    type="button"
                    onClick={() => onToggleShowSecrets()}
                    className="text-muted-foreground hover:text-foreground transition-colors ml-1"
                    aria-label={
                      showApiKey ? t("apiKeyInput.hide") : t("apiKeyInput.show")
                    }
                  >
                    {showApiKey ? <EyeOff size={12} /> : <Eye size={12} />}
                  </button>
                </>
              ) : (
                <span className="text-muted-foreground/50 italic">
                  {t("common.notSet")}
                </span>
              )}
            </div>
          </div>
        </div>
      )}

      {/* Copilot 模式：自动认证提示 */}
      {selectedTemplate === TEMPLATE_TYPES.GITHUB_COPILOT && (
        <div className="space-y-2 border-t border-border/50 pt-3">
          <p className="text-sm text-muted-foreground">
            {t("usageScript.copilotAutoAuth")}
          </p>
        </div>
      )}

      {/* 官方余额查询模式：自动提示 */}
      {selectedTemplate === TEMPLATE_TYPES.BALANCE && (
        <div className="space-y-3 border-t border-border/50 pt-3">
          <p className="text-sm text-muted-foreground">
            {t("usageScript.balanceHint")}
          </p>
          <div className="flex gap-2 flex-wrap">
            {BALANCE_PROVIDERS.filter((bp) =>
              bp.pattern.test(providerCredentials.baseUrl || ""),
            ).map((bp) => (
              <span
                key={bp.id}
                className="inline-flex items-center px-2.5 py-1 rounded-md bg-primary/10 text-primary text-xs font-medium"
              >
                {bp.label}
              </span>
            ))}
          </div>
        </div>
      )}

      {/* 官方订阅额度模式：自动提示 */}
      {selectedTemplate === TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION && (
        <div className="space-y-2 border-t border-border/50 pt-3">
          <p className="text-sm text-muted-foreground">
            {t("usageScript.officialSubscriptionHint")}
          </p>
        </div>
      )}

      {/* Coding Plan 模式：供应商选择 */}
      {selectedTemplate === TEMPLATE_TYPES.TOKEN_PLAN && (
        <div className="space-y-3 border-t border-border/50 pt-3">
          <p className="text-sm text-muted-foreground">
            {t("usageScript.tokenPlanHint")}
          </p>
          <div className="flex gap-2 flex-wrap">
            {CODING_PLAN_PROVIDERS.map((cp) => (
              <Button
                key={cp.id}
                type="button"
                variant={
                  script.codingPlanProvider === cp.id ? "default" : "outline"
                }
                size="sm"
                className={cn(
                  "rounded-lg border",
                  script.codingPlanProvider === cp.id
                    ? "shadow-sm"
                    : "bg-background text-muted-foreground hover:bg-accent hover:text-accent-foreground",
                )}
                onClick={() =>
                  onChange({ ...script, codingPlanProvider: cp.id })
                }
              >
                {cp.label}
              </Button>
            ))}
          </div>
        </div>
      )}
    </>
  );
}
