import { useTranslation } from "react-i18next";
import type { UsageScript } from "@/types";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { TEMPLATE_TYPES } from "@/config/constants";
import { SecretInput } from "../SecretInput";

export interface ScriptFieldProps {
  script: UsageScript;
  updateScript: (patch: Partial<UsageScript>) => void;
}

interface SecretVisibility {
  showApiKey: boolean;
  onToggleShowApiKey: () => void;
}

/** General template: optional API key / base URL overrides. */
function GeneralCredentialsFields({
  script,
  updateScript,
  showApiKey,
  onToggleShowApiKey,
}: ScriptFieldProps & SecretVisibility) {
  const { t } = useTranslation();
  return (
    <>
      <div className="space-y-2">
        <Label htmlFor="usage-api-key">
          API Key{" "}
          <span className="text-xs text-muted-foreground font-normal">
            ({t("usageScript.optional")})
          </span>
        </Label>
        <SecretInput
          id="usage-api-key"
          value={script.apiKey}
          onChange={(apiKey) => updateScript({ apiKey })}
          placeholder={t("usageScript.apiKeyPlaceholder")}
          visible={showApiKey}
          onToggleVisible={onToggleShowApiKey}
        />
      </div>

      <div className="space-y-2">
        <Label htmlFor="usage-base-url">
          {t("usageScript.baseUrl")}{" "}
          <span className="text-xs text-muted-foreground font-normal">
            ({t("usageScript.optional")})
          </span>
        </Label>
        <Input
          id="usage-base-url"
          type="text"
          value={script.baseUrl || ""}
          onChange={(e) => updateScript({ baseUrl: e.target.value })}
          placeholder={t("usageScript.baseUrlPlaceholder")}
          autoComplete="off"
          className="border-white/10"
        />
      </div>
    </>
  );
}

/** New API template: base URL, access token and user ID. */
function NewApiCredentialsFields({
  script,
  updateScript,
  showAccessToken,
  onToggleShowAccessToken,
}: ScriptFieldProps & {
  showAccessToken: boolean;
  onToggleShowAccessToken: () => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <div className="space-y-2">
        <Label htmlFor="usage-newapi-base-url">
          {t("usageScript.baseUrl")}
        </Label>
        <Input
          id="usage-newapi-base-url"
          type="text"
          value={script.baseUrl || ""}
          onChange={(e) => updateScript({ baseUrl: e.target.value })}
          placeholder="https://api.newapi.com"
          autoComplete="off"
          className="border-white/10"
        />
      </div>

      <div className="space-y-2">
        <Label htmlFor="usage-access-token">
          {t("usageScript.accessToken")}
        </Label>
        <SecretInput
          id="usage-access-token"
          value={script.accessToken}
          onChange={(accessToken) => updateScript({ accessToken })}
          placeholder={t("usageScript.accessTokenPlaceholder")}
          visible={showAccessToken}
          onToggleVisible={onToggleShowAccessToken}
        />
      </div>

      <div className="space-y-2">
        <Label htmlFor="usage-user-id">{t("usageScript.userId")}</Label>
        <Input
          id="usage-user-id"
          type="text"
          value={script.userId || ""}
          onChange={(e) => updateScript({ userId: e.target.value })}
          placeholder={t("usageScript.userIdPlaceholder")}
          autoComplete="off"
          className="border-white/10"
        />
      </div>
    </>
  );
}

/** Coding Plan + ZenMux: manually entered base URL and API key. */
function ZenMuxCredentialsFields({
  script,
  updateScript,
  showApiKey,
  onToggleShowApiKey,
}: ScriptFieldProps & SecretVisibility) {
  const { t } = useTranslation();
  return (
    <>
      <div className="space-y-2">
        <Label htmlFor="usage-zenmux-base-url">
          {t("usageScript.baseUrl")}
        </Label>
        <Input
          id="usage-zenmux-base-url"
          type="text"
          value={script.baseUrl || ""}
          onChange={(e) => updateScript({ baseUrl: e.target.value })}
          placeholder="https://api.zenmux.com/v1/..."
          autoComplete="off"
          className="border-white/10"
        />
      </div>

      <div className="space-y-2">
        <Label htmlFor="usage-zenmux-api-key">API Key</Label>
        <SecretInput
          id="usage-zenmux-api-key"
          value={script.apiKey}
          onChange={(apiKey) => updateScript({ apiKey })}
          placeholder="sk-..."
          visible={showApiKey}
          onToggleVisible={onToggleShowApiKey}
        />
      </div>
    </>
  );
}

interface CredentialsSectionProps extends ScriptFieldProps, SecretVisibility {
  selectedTemplate: string | null;
  showAccessToken: boolean;
  onToggleShowAccessToken: () => void;
}

/** Credential inputs for the script-based templates (and ZenMux). */
export function CredentialsSection({
  selectedTemplate,
  ...props
}: CredentialsSectionProps) {
  const { t } = useTranslation();
  return (
    <div className="space-y-4">
      <div className="flex items-start justify-between">
        <h4 className="text-sm font-medium text-foreground">
          {t("usageScript.credentialsConfig")}
        </h4>
        <p className="text-xs text-muted-foreground">
          {t("usageScript.credentialsHint")}
        </p>
      </div>

      <div className="grid gap-4 md:grid-cols-2">
        {selectedTemplate === TEMPLATE_TYPES.GENERAL && (
          <GeneralCredentialsFields {...props} />
        )}

        {selectedTemplate === TEMPLATE_TYPES.NEW_API && (
          <NewApiCredentialsFields {...props} />
        )}

        {selectedTemplate === TEMPLATE_TYPES.TOKEN_PLAN &&
          props.script.codingPlanProvider === "zenmux" && (
            <ZenMuxCredentialsFields {...props} />
          )}
      </div>
    </div>
  );
}
