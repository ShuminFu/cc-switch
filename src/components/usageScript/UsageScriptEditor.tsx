import type { Dispatch, SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import { Label } from "@/components/ui/label";
import JsonEditor from "@/components/JsonEditor";
import { useDarkMode } from "@/hooks/useDarkMode";
import type { UsageScript } from "@/types";
import { NATIVE_USAGE_TEMPLATES } from "./usageTemplates";

interface UsageScriptEditorProps {
  selectedTemplate: string | null;
  script: UsageScript;
  setScript: Dispatch<SetStateAction<UsageScript>>;
}

/** REF-16: extractor code editor and the scripting help (custom/general/New API templates). */
export function UsageScriptEditor({
  selectedTemplate,
  script,
  setScript,
}: UsageScriptEditorProps) {
  const { t } = useTranslation();
  const isDarkMode = useDarkMode();
  return (
    <>
      {/* 提取器代码 - 专用模板不需要 */}
      {!NATIVE_USAGE_TEMPLATES.has(selectedTemplate || "") && (
        <div className="space-y-4 glass rounded-xl border border-white/10 p-6">
          <div className="flex items-center justify-between">
            <Label className="text-base font-medium">
              {t("usageScript.extractorCode")}
            </Label>
            <div className="text-xs text-muted-foreground">
              {t("usageScript.extractorHint")}
            </div>
          </div>
          <JsonEditor
            id="usage-code"
            value={script.code || ""}
            onChange={(value) =>
              setScript((prev) => ({ ...prev, code: value }))
            }
            height={480}
            language="javascript"
            showMinimap={false}
            darkMode={isDarkMode}
          />
        </div>
      )}

      {/* 帮助信息 - 专用模板不需要 */}
      {!NATIVE_USAGE_TEMPLATES.has(selectedTemplate || "") && (
        <div className="glass rounded-xl border border-white/10 p-6 text-sm text-foreground/90">
          <h4 className="font-medium mb-2">{t("usageScript.scriptHelp")}</h4>
          <div className="space-y-3 text-xs">
            <div>
              <strong>{t("usageScript.configFormat")}</strong>
              <pre className="mt-1 p-2 bg-black/20 text-foreground rounded-sm border border-white/10 text-[11px] overflow-x-auto">
                {`({
  request: {
    url: "{{baseUrl}}/api/usage",
    method: "POST",
    headers: {
      "Authorization": "Bearer {{apiKey}}",
      "User-Agent": "cc-switch/1.0"
    }
  },
  extractor: function(response) {
    return {
      isValid: !response.error,
      remaining: response.balance,
      unit: "USD"
    };
  }
})`}
              </pre>
            </div>

            <div>
              <strong>{t("usageScript.extractorFormat")}</strong>
              <ul className="mt-1 space-y-0.5 ml-2">
                <li>{t("usageScript.fieldIsValid")}</li>
                <li>{t("usageScript.fieldInvalidMessage")}</li>
                <li>{t("usageScript.fieldRemaining")}</li>
                <li>{t("usageScript.fieldUnit")}</li>
                <li>{t("usageScript.fieldPlanName")}</li>
                <li>{t("usageScript.fieldTotal")}</li>
                <li>{t("usageScript.fieldUsed")}</li>
                <li>{t("usageScript.fieldExtra")}</li>
              </ul>
            </div>

            <div className="text-muted-foreground">
              <strong>{t("usageScript.tips")}</strong>
              <ul className="mt-1 space-y-0.5 ml-2">
                <li>
                  {t("usageScript.tip1", {
                    apiKey: "{{apiKey}}",
                    baseUrl: "{{baseUrl}}",
                  })}
                </li>
                <li>{t("usageScript.tip2")}</li>
                <li>{t("usageScript.tip3")}</li>
              </ul>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
