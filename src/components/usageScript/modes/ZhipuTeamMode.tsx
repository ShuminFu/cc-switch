import { ExternalLink } from "lucide-react";
import { useTranslation } from "react-i18next";
import { settingsApi } from "@/lib/api";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { ZHIPU_TEAM_USAGE_URL } from "../templates";
import type { ScriptFieldProps } from "./CredentialsSection";

/** 智谱团队套餐：需组织 ID + 项目 ID（api_key 沿用供应商推理凭据） */
export function ZhipuTeamMode({ script, updateScript }: ScriptFieldProps) {
  const { t } = useTranslation();
  return (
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
            onClick={() => settingsApi.openExternal(ZHIPU_TEAM_USAGE_URL)}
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
              updateScript({ teamOrganizationId: e.target.value })
            }
            placeholder={t("usageScript.organizationIdPlaceholder")}
            autoComplete="off"
            className="border-white/10"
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
            onChange={(e) => updateScript({ teamProjectId: e.target.value })}
            placeholder={t("usageScript.projectIdPlaceholder")}
            autoComplete="off"
            className="border-white/10"
          />
        </div>
      </div>
    </div>
  );
}
