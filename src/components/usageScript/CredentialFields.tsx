import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { UsageScript } from "@/types";
import { TEMPLATE_TYPES, type TemplateType } from "@/config/constants";
import { CredentialSectionHeader, TextField } from "./fields";

/**
 * Volcengine account AccessKey console (IAM). Usage is read from the control
 * plane, which needs AK/SK signing separate from the inference API key.
 */
const VOLCENGINE_KEY_CONSOLE_URL =
  "https://console.volcengine.com/iam/keymanage";
// Zhipu team plan usage page (organization / project ids are shown there).
const ZHIPU_TEAM_USAGE_URL = "https://bigmodel.cn/coding-plan/team/usage-stats";

interface CredentialFieldsProps {
  template: TemplateType;
  script: UsageScript;
  onChange: (patch: Partial<UsageScript>) => void;
}

/** Template-specific credential inputs (only the selected template's fields). */
export function CredentialFields({
  template,
  script,
  onChange,
}: CredentialFieldsProps) {
  const { t } = useTranslation();
  const [showSecret, setShowSecret] = useState(false);
  const [showAccessToken, setShowAccessToken] = useState(false);
  const secret = {
    visible: showSecret,
    onToggle: () => setShowSecret((v) => !v),
  };
  const planProvider =
    template === TEMPLATE_TYPES.TOKEN_PLAN ? script.codingPlanProvider : null;
  const optional = (label: string) => (
    <>
      {label}{" "}
      <span className="text-xs text-muted-foreground font-normal">
        ({t("usageScript.optional")})
      </span>
    </>
  );

  if (
    template === TEMPLATE_TYPES.GENERAL ||
    template === TEMPLATE_TYPES.NEW_API ||
    planProvider === "zenmux"
  ) {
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
          {template === TEMPLATE_TYPES.GENERAL && (
            <>
              <TextField
                id="usage-api-key"
                label={optional("API Key")}
                value={script.apiKey}
                onChange={(apiKey) => onChange({ apiKey })}
                placeholder={t("usageScript.apiKeyPlaceholder")}
                secret={secret}
              />
              <TextField
                id="usage-base-url"
                label={optional(t("usageScript.baseUrl"))}
                value={script.baseUrl}
                onChange={(baseUrl) => onChange({ baseUrl })}
                placeholder={t("usageScript.baseUrlPlaceholder")}
              />
            </>
          )}
          {template === TEMPLATE_TYPES.NEW_API && (
            <>
              <TextField
                id="usage-newapi-base-url"
                label={t("usageScript.baseUrl")}
                value={script.baseUrl}
                onChange={(baseUrl) => onChange({ baseUrl })}
                placeholder="https://api.newapi.com"
              />
              <TextField
                id="usage-access-token"
                label={t("usageScript.accessToken")}
                value={script.accessToken}
                onChange={(accessToken) => onChange({ accessToken })}
                placeholder={t("usageScript.accessTokenPlaceholder")}
                secret={{
                  visible: showAccessToken,
                  onToggle: () => setShowAccessToken((v) => !v),
                }}
              />
              <TextField
                id="usage-user-id"
                label={t("usageScript.userId")}
                value={script.userId}
                onChange={(userId) => onChange({ userId })}
                placeholder={t("usageScript.userIdPlaceholder")}
              />
            </>
          )}
          {planProvider === "zenmux" && (
            <>
              <TextField
                id="usage-zenmux-base-url"
                label={t("usageScript.baseUrl")}
                value={script.baseUrl}
                onChange={(baseUrl) => onChange({ baseUrl })}
                placeholder="https://api.zenmux.com/v1/..."
              />
              <TextField
                id="usage-zenmux-api-key"
                label="API Key"
                value={script.apiKey}
                onChange={(apiKey) => onChange({ apiKey })}
                placeholder="sk-..."
                secret={secret}
              />
            </>
          )}
        </div>
      </div>
    );
  }

  if (planProvider === "volcengine") {
    return (
      <div className="space-y-4">
        <CredentialSectionHeader
          hint={t("usageScript.volcengineAkSkHint")}
          linkLabel={t("usageScript.volcengineKeyConsoleLink")}
          url={VOLCENGINE_KEY_CONSOLE_URL}
        />
        <div className="grid gap-4 md:grid-cols-2">
          <TextField
            id="usage-volcengine-ak"
            label={t("usageScript.accessKeyId")}
            value={script.accessKeyId}
            onChange={(accessKeyId) => onChange({ accessKeyId })}
            placeholder="AKLT..."
          />
          <TextField
            id="usage-volcengine-sk"
            label={t("usageScript.secretAccessKey")}
            value={script.secretAccessKey}
            onChange={(secretAccessKey) => onChange({ secretAccessKey })}
            placeholder="••••••••"
            secret={secret}
          />
        </div>
      </div>
    );
  }

  if (planProvider === "zhipu_team") {
    return (
      <div className="space-y-4">
        <CredentialSectionHeader
          hint={t("usageScript.zhipuTeamHint")}
          linkLabel={t("usageScript.zhipuTeamConsoleLink")}
          url={ZHIPU_TEAM_USAGE_URL}
        />
        <div className="grid gap-4 md:grid-cols-2">
          <TextField
            id="usage-zhipu-team-org"
            label={t("usageScript.organizationId")}
            value={script.teamOrganizationId}
            onChange={(teamOrganizationId) => onChange({ teamOrganizationId })}
            placeholder={t("usageScript.organizationIdPlaceholder")}
          />
          <TextField
            id="usage-zhipu-team-project"
            label={t("usageScript.projectId")}
            value={script.teamProjectId}
            onChange={(teamProjectId) => onChange({ teamProjectId })}
            placeholder={t("usageScript.projectIdPlaceholder")}
          />
        </div>
      </div>
    );
  }

  return null;
}
