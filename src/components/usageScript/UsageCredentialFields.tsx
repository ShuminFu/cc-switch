import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ExternalLink, Eye, EyeOff } from "lucide-react";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { settingsApi } from "@/lib/api";
import { TEMPLATE_TYPES } from "@/config/constants";
import type { UsageScript } from "@/types";
import { VOLCENGINE_KEY_CONSOLE_URL, ZHIPU_TEAM_USAGE_URL } from "./templates";

interface UsageCredentialFieldsProps {
  selectedTemplate: string | null;
  script: UsageScript;
  onChange: (script: UsageScript) => void;
  showSecrets: boolean;
  onToggleShowSecrets: () => void;
}

/**
 * Credential inputs of the selected template: API key / base URL overrides
 * (general, New API, ZenMux), Volcengine AK/SK and Zhipu team IDs.
 */
export function UsageCredentialFields({
  selectedTemplate,
  script,
  onChange,
  showSecrets: showApiKey,
  onToggleShowSecrets,
}: UsageCredentialFieldsProps) {
  const { t } = useTranslation();
  const [showAccessToken, setShowAccessToken] = useState(false);
  const shouldShowCredentialsConfig =
    selectedTemplate === TEMPLATE_TYPES.GENERAL ||
    selectedTemplate === TEMPLATE_TYPES.NEW_API ||
    (selectedTemplate === TEMPLATE_TYPES.TOKEN_PLAN &&
      script.codingPlanProvider === "zenmux");

  return (
    <>
      {/* 凭证配置 */}
      {shouldShowCredentialsConfig && (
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
              <>
                <div className="space-y-2">
                  <Label htmlFor="usage-api-key">
                    API Key{" "}
                    <span className="text-xs text-muted-foreground font-normal">
                      ({t("usageScript.optional")})
                    </span>
                  </Label>
                  <div className="relative">
                    <Input
                      id="usage-api-key"
                      type={showApiKey ? "text" : "password"}
                      value={script.apiKey || ""}
                      onChange={(e) =>
                        onChange({ ...script, apiKey: e.target.value })
                      }
                      placeholder={t("usageScript.apiKeyPlaceholder")}
                      autoComplete="off"
                      className="border-border/50"
                    />
                    {script.apiKey && (
                      <button
                        type="button"
                        onClick={onToggleShowSecrets}
                        className="absolute inset-y-0 right-0 flex items-center pr-3 text-muted-foreground hover:text-foreground transition-colors"
                        aria-label={
                          showApiKey
                            ? t("apiKeyInput.hide")
                            : t("apiKeyInput.show")
                        }
                      >
                        {showApiKey ? <EyeOff size={16} /> : <Eye size={16} />}
                      </button>
                    )}
                  </div>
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
                    onChange={(e) =>
                      onChange({ ...script, baseUrl: e.target.value })
                    }
                    placeholder={t("usageScript.baseUrlPlaceholder")}
                    autoComplete="off"
                    className="border-border/50"
                  />
                </div>
              </>
            )}

            {selectedTemplate === TEMPLATE_TYPES.NEW_API && (
              <>
                <div className="space-y-2">
                  <Label htmlFor="usage-newapi-base-url">
                    {t("usageScript.baseUrl")}
                  </Label>
                  <Input
                    id="usage-newapi-base-url"
                    type="text"
                    value={script.baseUrl || ""}
                    onChange={(e) =>
                      onChange({ ...script, baseUrl: e.target.value })
                    }
                    placeholder="https://api.newapi.com"
                    autoComplete="off"
                    className="border-border/50"
                  />
                </div>

                <div className="space-y-2">
                  <Label htmlFor="usage-access-token">
                    {t("usageScript.accessToken")}
                  </Label>
                  <div className="relative">
                    <Input
                      id="usage-access-token"
                      type={showAccessToken ? "text" : "password"}
                      value={script.accessToken || ""}
                      onChange={(e) =>
                        onChange({
                          ...script,
                          accessToken: e.target.value,
                        })
                      }
                      placeholder={t("usageScript.accessTokenPlaceholder")}
                      autoComplete="off"
                      className="border-border/50"
                    />
                    {script.accessToken && (
                      <button
                        type="button"
                        onClick={() => setShowAccessToken(!showAccessToken)}
                        className="absolute inset-y-0 right-0 flex items-center pr-3 text-muted-foreground hover:text-foreground transition-colors"
                        aria-label={
                          showAccessToken
                            ? t("apiKeyInput.hide")
                            : t("apiKeyInput.show")
                        }
                      >
                        {showAccessToken ? (
                          <EyeOff size={16} />
                        ) : (
                          <Eye size={16} />
                        )}
                      </button>
                    )}
                  </div>
                </div>

                <div className="space-y-2">
                  <Label htmlFor="usage-user-id">
                    {t("usageScript.userId")}
                  </Label>
                  <Input
                    id="usage-user-id"
                    type="text"
                    value={script.userId || ""}
                    onChange={(e) =>
                      onChange({ ...script, userId: e.target.value })
                    }
                    placeholder={t("usageScript.userIdPlaceholder")}
                    autoComplete="off"
                    className="border-border/50"
                  />
                </div>
              </>
            )}

            {selectedTemplate === TEMPLATE_TYPES.TOKEN_PLAN &&
              script.codingPlanProvider === "zenmux" && (
                <>
                  <div className="space-y-2">
                    <Label htmlFor="usage-zenmux-base-url">
                      {t("usageScript.baseUrl")}
                    </Label>
                    <Input
                      id="usage-zenmux-base-url"
                      type="text"
                      value={script.baseUrl || ""}
                      onChange={(e) =>
                        onChange({ ...script, baseUrl: e.target.value })
                      }
                      placeholder="https://api.zenmux.com/v1/..."
                      autoComplete="off"
                      className="border-border/50"
                    />
                  </div>

                  <div className="space-y-2">
                    <Label htmlFor="usage-zenmux-api-key">API Key</Label>
                    <div className="relative">
                      <Input
                        id="usage-zenmux-api-key"
                        type={showApiKey ? "text" : "password"}
                        value={script.apiKey || ""}
                        onChange={(e) =>
                          onChange({
                            ...script,
                            apiKey: e.target.value,
                          })
                        }
                        placeholder="sk-..."
                        autoComplete="off"
                        className="border-border/50"
                      />
                      {script.apiKey && (
                        <button
                          type="button"
                          onClick={onToggleShowSecrets}
                          className="absolute inset-y-0 right-0 flex items-center pr-3 text-muted-foreground hover:text-foreground transition-colors"
                          aria-label={
                            showApiKey
                              ? t("apiKeyInput.hide")
                              : t("apiKeyInput.show")
                          }
                        >
                          {showApiKey ? (
                            <EyeOff size={16} />
                          ) : (
                            <Eye size={16} />
                          )}
                        </button>
                      )}
                    </div>
                  </div>
                </>
              )}
          </div>
        </div>
      )}

      {/* 火山方舟：控制面用量查询需账号 AK/SK（与推理 Key 是两套凭据） */}
      {selectedTemplate === TEMPLATE_TYPES.TOKEN_PLAN &&
        script.codingPlanProvider === "volcengine" && (
          <div className="space-y-4">
            <div>
              <h4 className="text-sm font-medium text-foreground">
                {t("usageScript.credentialsConfig")}
              </h4>
              <p className="text-xs text-muted-foreground mt-1 leading-relaxed">
                {t("usageScript.volcengineAkSkHint")}
              </p>
              <p className="text-xs text-muted-foreground mt-1.5">
                {t("usageScript.volcengineKeyConsoleLink")}{" "}
                <button
                  type="button"
                  onClick={() =>
                    void settingsApi.openExternal(VOLCENGINE_KEY_CONSOLE_URL)
                  }
                  className="inline-flex items-center gap-1 text-blue-400 dark:text-blue-500 hover:text-blue-500 dark:hover:text-blue-400 transition-colors break-all align-baseline underline-offset-2 hover:underline"
                >
                  {VOLCENGINE_KEY_CONSOLE_URL}
                  <ExternalLink size={12} className="shrink-0" />
                </button>
              </p>
            </div>

            <div className="grid gap-4 md:grid-cols-2">
              <div className="space-y-2">
                <Label htmlFor="usage-volcengine-ak">
                  {t("usageScript.accessKeyId")}
                </Label>
                <Input
                  id="usage-volcengine-ak"
                  type="text"
                  value={script.accessKeyId || ""}
                  onChange={(e) =>
                    onChange({
                      ...script,
                      accessKeyId: e.target.value,
                    })
                  }
                  placeholder="AKLT..."
                  autoComplete="off"
                  className="border-border/50"
                />
              </div>

              <div className="space-y-2">
                <Label htmlFor="usage-volcengine-sk">
                  {t("usageScript.secretAccessKey")}
                </Label>
                <div className="relative">
                  <Input
                    id="usage-volcengine-sk"
                    type={showApiKey ? "text" : "password"}
                    value={script.secretAccessKey || ""}
                    onChange={(e) =>
                      onChange({
                        ...script,
                        secretAccessKey: e.target.value,
                      })
                    }
                    placeholder="••••••••"
                    autoComplete="off"
                    className="border-border/50"
                  />
                  {script.secretAccessKey && (
                    <button
                      type="button"
                      onClick={onToggleShowSecrets}
                      className="absolute inset-y-0 right-0 flex items-center pr-3 text-muted-foreground hover:text-foreground transition-colors"
                      aria-label={
                        showApiKey
                          ? t("apiKeyInput.hide")
                          : t("apiKeyInput.show")
                      }
                    >
                      {showApiKey ? <EyeOff size={16} /> : <Eye size={16} />}
                    </button>
                  )}
                </div>
              </div>
            </div>
          </div>
        )}

      {/* 智谱团队套餐：需组织 ID + 项目 ID（api_key 沿用供应商推理凭据） */}
      {selectedTemplate === TEMPLATE_TYPES.TOKEN_PLAN &&
        script.codingPlanProvider === "zhipu_team" && (
          <div className="space-y-4">
            <div>
              <h4 className="text-sm font-medium text-foreground">
                {t("usageScript.credentialsConfig")}
              </h4>
              <p className="text-xs text-muted-foreground mt-1 leading-relaxed">
                {t("usageScript.zhipuTeamHint")}
              </p>
              <p className="text-xs text-muted-foreground mt-1.5">
                {t("usageScript.zhipuTeamConsoleLink")}{" "}
                <button
                  type="button"
                  onClick={() =>
                    void settingsApi.openExternal(ZHIPU_TEAM_USAGE_URL)
                  }
                  className="inline-flex items-center gap-1 text-blue-400 dark:text-blue-500 hover:text-blue-500 dark:hover:text-blue-400 transition-colors break-all align-baseline underline-offset-2 hover:underline"
                >
                  {ZHIPU_TEAM_USAGE_URL}
                  <ExternalLink size={12} className="shrink-0" />
                </button>
              </p>
            </div>

            <div className="grid gap-4 md:grid-cols-2">
              <div className="space-y-2">
                <Label htmlFor="usage-zhipu-team-org">
                  {t("usageScript.organizationId")}
                </Label>
                <Input
                  id="usage-zhipu-team-org"
                  type="text"
                  value={script.teamOrganizationId || ""}
                  onChange={(e) =>
                    onChange({
                      ...script,
                      teamOrganizationId: e.target.value,
                    })
                  }
                  placeholder={t("usageScript.organizationIdPlaceholder")}
                  autoComplete="off"
                  className="border-border/50"
                />
              </div>

              <div className="space-y-2">
                <Label htmlFor="usage-zhipu-team-project">
                  {t("usageScript.projectId")}
                </Label>
                <Input
                  id="usage-zhipu-team-project"
                  type="text"
                  value={script.teamProjectId || ""}
                  onChange={(e) =>
                    onChange({
                      ...script,
                      teamProjectId: e.target.value,
                    })
                  }
                  placeholder={t("usageScript.projectIdPlaceholder")}
                  autoComplete="off"
                  className="border-border/50"
                />
              </div>
            </div>
          </div>
        )}
    </>
  );
}
