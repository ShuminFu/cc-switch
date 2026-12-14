import { useState } from "react";
import { Eye, EyeOff } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import type { UsageScript } from "@/types";
import { TEMPLATE_TYPES, type TemplateType } from "@/config/constants";
import { CODING_PLAN_PROVIDERS } from "@/config/codingPlanProviders";
import {
  BALANCE_PROVIDERS,
  TEMPLATES,
  type UsageCredentials,
} from "./templates";

const choiceClass = (selected: boolean) =>
  cn(
    "rounded-lg border",
    selected
      ? "shadow-sm"
      : "bg-background text-muted-foreground hover:bg-accent hover:text-accent-foreground",
  );

interface TemplatePickerProps {
  templates: TemplateType[];
  selected: TemplateType;
  onSelect: (template: TemplateType) => void;
}

export function TemplatePicker({
  templates,
  selected,
  onSelect,
}: TemplatePickerProps) {
  const { t } = useTranslation();
  return (
    <div className="flex gap-2 flex-wrap">
      {templates.map((name) => (
        <Button
          key={name}
          type="button"
          variant={selected === name ? "default" : "outline"}
          size="sm"
          className={choiceClass(selected === name)}
          onClick={() => onSelect(name)}
        >
          {t(TEMPLATES[name].nameKey)}
        </Button>
      ))}
    </div>
  );
}

function VariableValue({
  name,
  value,
  masked,
}: {
  name: string;
  value?: string;
  masked?: boolean;
}) {
  const { t } = useTranslation();
  const [visible, setVisible] = useState(false);
  return (
    <div className="flex items-center gap-2 py-1">
      <code className="text-emerald-500 dark:text-emerald-400 font-mono shrink-0">
        {`{{${name}}}`}
      </code>
      <span className="text-muted-foreground/50">=</span>
      {value ? (
        <>
          <code className="text-foreground/70 break-all font-mono">
            {masked && !visible ? "••••••••" : value}
          </code>
          {masked && (
            <button
              type="button"
              onClick={() => setVisible((v) => !v)}
              className="text-muted-foreground hover:text-foreground transition-colors ml-1"
              aria-label={
                visible ? t("apiKeyInput.hide") : t("apiKeyInput.show")
              }
            >
              {visible ? <EyeOff size={12} /> : <Eye size={12} />}
            </button>
          )}
        </>
      ) : (
        <span className="text-muted-foreground/50 italic">
          {t("common.notSet") || "未设置"}
        </span>
      )}
    </div>
  );
}

interface TemplateDetailsProps {
  template: TemplateType;
  script: UsageScript;
  /** Provider credentials (for detection hints). */
  credentials: UsageCredentials;
  /** Values injected for {{apiKey}}/{{baseUrl}} in custom scripts. */
  scriptCredentials: UsageCredentials;
  onCodingPlanProviderChange: (id: string) => void;
}

/** Per-template explanation shown under the picker. */
export function TemplateDetails({
  template,
  script,
  credentials,
  scriptCredentials,
  onCodingPlanProviderChange,
}: TemplateDetailsProps) {
  const { t } = useTranslation();
  const hint = (key: string) => (
    <p className="text-sm text-muted-foreground">{t(key)}</p>
  );

  switch (template) {
    case TEMPLATE_TYPES.CUSTOM:
      return (
        <div className="space-y-2 border-t border-white/10 pt-3">
          <h4 className="text-sm font-medium text-foreground">
            {t("usageScript.supportedVariables")}
          </h4>
          <div className="space-y-1 text-xs">
            <VariableValue name="baseUrl" value={scriptCredentials.baseUrl} />
            <VariableValue
              name="apiKey"
              value={scriptCredentials.apiKey}
              masked
            />
          </div>
        </div>
      );
    case TEMPLATE_TYPES.GITHUB_COPILOT:
      return (
        <div className="space-y-2 border-t border-white/10 pt-3">
          {hint("usageScript.copilotAutoAuth")}
        </div>
      );
    case TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION:
      return (
        <div className="space-y-2 border-t border-white/10 pt-3">
          {hint("usageScript.officialSubscriptionHint")}
        </div>
      );
    case TEMPLATE_TYPES.BALANCE:
      return (
        <div className="space-y-3 border-t border-white/10 pt-3">
          {hint("usageScript.balanceHint")}
          <div className="flex gap-2 flex-wrap">
            {BALANCE_PROVIDERS.filter((bp) =>
              bp.pattern.test(credentials.baseUrl || ""),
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
      );
    case TEMPLATE_TYPES.TOKEN_PLAN:
      return (
        <div className="space-y-3 border-t border-white/10 pt-3">
          {hint("usageScript.tokenPlanHint")}
          <div className="flex gap-2 flex-wrap">
            {CODING_PLAN_PROVIDERS.map((cp) => (
              <Button
                key={cp.id}
                type="button"
                variant={
                  script.codingPlanProvider === cp.id ? "default" : "outline"
                }
                size="sm"
                className={choiceClass(script.codingPlanProvider === cp.id)}
                onClick={() => onCodingPlanProviderChange(cp.id)}
              >
                {cp.labelKey
                  ? t(cp.labelKey, { defaultValue: cp.label })
                  : cp.label}
              </Button>
            ))}
          </div>
        </div>
      );
    default:
      return null;
  }
}
