/**
 * Upstream format of a Codex provider: Chat Completions needs the routing
 * takeover (the proxy converts), Responses connects natively, Anthropic
 * Messages adds auth-field, client-emulation and output-ceiling options.
 */
import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { ClaudeApiKeyField, CodexApiFormat } from "@/types";

export interface CodexUpstreamFormatSectionProps {
  apiFormat: CodexApiFormat;
  onApiFormatChange: (format: CodexApiFormat) => void;
  anthropicAuthField: ClaudeApiKeyField;
  onAnthropicAuthFieldChange: (value: ClaudeApiKeyField) => void;
  impersonateClaudeCode: boolean;
  onImpersonateClaudeCodeChange: (value: boolean) => void;
  maxOutputTokens: string;
  onMaxOutputTokensChange: (value: string) => void;
}

export function CodexUpstreamFormatSection({
  apiFormat,
  onApiFormatChange,
  anthropicAuthField,
  onAnthropicAuthFieldChange,
  impersonateClaudeCode,
  onImpersonateClaudeCodeChange,
  maxOutputTokens,
  onMaxOutputTokensChange,
}: CodexUpstreamFormatSectionProps) {
  const { t } = useTranslation();
  const isAnthropicFormat = apiFormat === "anthropic";
  return (
    <div className="space-y-3">
      <div className="space-y-1.5">
        <FormLabel htmlFor="codex-upstream-format">
          {t("codexConfig.upstreamFormatLabel")}
        </FormLabel>
        <Select
          value={apiFormat}
          onValueChange={(value) => onApiFormatChange(value as CodexApiFormat)}
        >
          <SelectTrigger id="codex-upstream-format" className="w-full">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="openai_chat">
              {t("codexConfig.upstreamFormatChat")}
            </SelectItem>
            <SelectItem value="openai_responses">
              {t("codexConfig.upstreamFormatResponses")}
            </SelectItem>
            <SelectItem value="anthropic">
              {t("codexConfig.upstreamFormatAnthropic")}
            </SelectItem>
          </SelectContent>
        </Select>
        <p className="text-xs leading-relaxed text-muted-foreground">
          {t("codexConfig.upstreamFormatHint")}
        </p>
      </div>

      {isAnthropicFormat && (
        <>
          <div className="space-y-1.5">
            <FormLabel htmlFor="codex-anthropic-auth-field">
              {t("codexConfig.anthropicAuthFieldLabel")}
            </FormLabel>
            <Select
              value={anthropicAuthField}
              onValueChange={(value) =>
                onAnthropicAuthFieldChange(value as ClaudeApiKeyField)
              }
            >
              <SelectTrigger id="codex-anthropic-auth-field" className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="ANTHROPIC_AUTH_TOKEN">
                  {t("codexConfig.anthropicAuthFieldAuthToken")}
                </SelectItem>
                <SelectItem value="ANTHROPIC_API_KEY">
                  {t("codexConfig.anthropicAuthFieldApiKey")}
                </SelectItem>
              </SelectContent>
            </Select>
            <p className="text-xs leading-relaxed text-muted-foreground">
              {t("codexConfig.anthropicAuthFieldHint")}
            </p>
          </div>

          <div className="flex items-center justify-between gap-4 border-t border-border-default pt-3">
            <div className="space-y-1">
              <FormLabel>
                {t("codexConfig.impersonateClaudeCodeLabel")}
              </FormLabel>
              <p className="text-xs leading-relaxed text-muted-foreground">
                {t("codexConfig.impersonateClaudeCodeHint")}
              </p>
            </div>
            <Switch
              checked={impersonateClaudeCode}
              onCheckedChange={onImpersonateClaudeCodeChange}
              aria-label={t("codexConfig.impersonateClaudeCodeLabel")}
            />
          </div>

          <div className="space-y-1.5 border-t border-border-default pt-3">
            <FormLabel htmlFor="codex-anthropic-max-output-tokens">
              {t("codexConfig.maxOutputTokensLabel")}
            </FormLabel>
            <Input
              id="codex-anthropic-max-output-tokens"
              type="number"
              min={1}
              inputMode="numeric"
              value={maxOutputTokens}
              onChange={(event) =>
                onMaxOutputTokensChange(
                  event.target.value.replace(/[^\d]/g, ""),
                )
              }
              placeholder={t("codexConfig.maxOutputTokensPlaceholder")}
            />
            <p className="text-xs leading-relaxed text-muted-foreground">
              {t("codexConfig.maxOutputTokensHint")}
            </p>
          </div>
        </>
      )}
    </div>
  );
}
