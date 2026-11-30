import { Eye, EyeOff } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { ProviderCredentials } from "../templates";

interface CustomModeProps {
  /** {{apiKey}}/{{baseUrl}} values that will actually be injected. */
  credentials: ProviderCredentials;
  showApiKey: boolean;
  onToggleShowApiKey: () => void;
}

/** Custom template: lists the supported variables and their current values. */
export function CustomMode({
  credentials,
  showApiKey,
  onToggleShowApiKey,
}: CustomModeProps) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2 border-t border-white/10 pt-3">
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
          {credentials.baseUrl ? (
            <code className="text-foreground/70 break-all font-mono">
              {credentials.baseUrl}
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
          {credentials.apiKey ? (
            <>
              {showApiKey ? (
                <code className="text-foreground/70 break-all font-mono">
                  {credentials.apiKey}
                </code>
              ) : (
                <code className="text-foreground/70 font-mono">••••••••</code>
              )}
              <button
                type="button"
                onClick={onToggleShowApiKey}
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
  );
}
