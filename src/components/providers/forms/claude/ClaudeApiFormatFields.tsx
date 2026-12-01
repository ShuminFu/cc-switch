/**
 * Request format and auth env var of a Claude provider (CCS-1211).
 */
import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { ClaudeApiFormat, ClaudeApiKeyField } from "@/types";

export function ClaudeApiFormatFields({
  showApiFormat,
  apiFormat,
  onApiFormatChange,
  apiKeyField,
  onApiKeyFieldChange,
}: {
  /** Cloud providers have a fixed format; the picker is hidden for them. */
  showApiFormat: boolean;
  apiFormat: ClaudeApiFormat;
  onApiFormatChange: (format: ClaudeApiFormat) => void;
  apiKeyField: ClaudeApiKeyField;
  onApiKeyFieldChange: (field: ClaudeApiKeyField) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      {showApiFormat && (
        <div className="space-y-2">
          <FormLabel htmlFor="apiFormat">
            {t("providerForm.apiFormat")}
          </FormLabel>
          <Select value={apiFormat} onValueChange={onApiFormatChange}>
            <SelectTrigger id="apiFormat" className="w-full">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="anthropic">
                {t("providerForm.apiFormatAnthropic")}
              </SelectItem>
              <SelectItem value="openai_chat">
                {t("providerForm.apiFormatOpenAIChat")}
              </SelectItem>
              <SelectItem value="openai_responses">
                {t("providerForm.apiFormatOpenAIResponses")}
              </SelectItem>
              <SelectItem value="gemini_native">
                {t("providerForm.apiFormatGeminiNative")}
              </SelectItem>
            </SelectContent>
          </Select>
          <p className="text-xs text-muted-foreground">
            {t("providerForm.apiFormatHint")}
          </p>
        </div>
      )}

      <div className="space-y-2">
        <FormLabel>{t("providerForm.authField")}</FormLabel>
        <Select
          value={apiKeyField}
          onValueChange={(v) => onApiKeyFieldChange(v as ClaudeApiKeyField)}
        >
          <SelectTrigger>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="ANTHROPIC_AUTH_TOKEN">
              {t("providerForm.authFieldAuthToken")}
            </SelectItem>
            <SelectItem value="ANTHROPIC_API_KEY">
              {t("providerForm.authFieldApiKey")}
            </SelectItem>
          </SelectContent>
        </Select>
        <p className="text-xs text-muted-foreground">
          {t("providerForm.authFieldHint")}
        </p>
      </div>
    </>
  );
}
