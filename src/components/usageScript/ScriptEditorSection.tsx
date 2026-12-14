import { useTranslation } from "react-i18next";
import JsonEditor from "@/components/JsonEditor";
import { Label } from "@/components/ui/label";

const EXAMPLE_SCRIPT = `({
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
})`;

const EXTRACTOR_FIELDS = [
  "fieldIsValid",
  "fieldInvalidMessage",
  "fieldRemaining",
  "fieldUnit",
  "fieldPlanName",
  "fieldTotal",
  "fieldUsed",
  "fieldExtra",
] as const;

interface ScriptEditorSectionProps {
  code: string;
  onChange: (code: string) => void;
}

/** Extractor script editor plus the script format help. */
export function ScriptEditorSection({
  code,
  onChange,
}: ScriptEditorSectionProps) {
  const { t } = useTranslation();
  return (
    <>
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
          value={code}
          onChange={onChange}
          height={480}
          language="javascript"
        />
      </div>

      <div className="glass rounded-xl border border-white/10 p-6 text-sm text-foreground/90">
        <h4 className="font-medium mb-2">{t("usageScript.scriptHelp")}</h4>
        <div className="space-y-3 text-xs">
          <div>
            <strong>{t("usageScript.configFormat")}</strong>
            <pre className="mt-1 p-2 bg-black/20 text-foreground rounded border border-white/10 text-[10px] overflow-x-auto">
              {EXAMPLE_SCRIPT}
            </pre>
          </div>

          <div>
            <strong>{t("usageScript.extractorFormat")}</strong>
            <ul className="mt-1 space-y-0.5 ml-2">
              {EXTRACTOR_FIELDS.map((key) => (
                <li key={key}>{t(`usageScript.${key}`)}</li>
              ))}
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
    </>
  );
}
