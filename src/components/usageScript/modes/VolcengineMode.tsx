import { ExternalLink } from "lucide-react";
import { useTranslation } from "react-i18next";
import { settingsApi } from "@/lib/api";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { SecretInput } from "../SecretInput";
import { VOLCENGINE_KEY_CONSOLE_URL } from "../templates";
import type { ScriptFieldProps } from "./CredentialsSection";

/** 火山方舟：控制面用量查询需账号 AK/SK（与推理 Key 是两套凭据） */
export function VolcengineMode({
  script,
  updateScript,
  showApiKey,
  onToggleShowApiKey,
}: ScriptFieldProps & {
  showApiKey: boolean;
  onToggleShowApiKey: () => void;
}) {
  const { t } = useTranslation();
  return (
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
            onClick={() => settingsApi.openExternal(VOLCENGINE_KEY_CONSOLE_URL)}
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
            onChange={(e) => updateScript({ accessKeyId: e.target.value })}
            placeholder="AKLT..."
            autoComplete="off"
            className="border-white/10"
          />
        </div>

        <div className="space-y-2">
          <Label htmlFor="usage-volcengine-sk">
            {t("usageScript.secretAccessKey")}
          </Label>
          <SecretInput
            id="usage-volcengine-sk"
            value={script.secretAccessKey}
            onChange={(secretAccessKey) => updateScript({ secretAccessKey })}
            placeholder="••••••••"
            visible={showApiKey}
            onToggleVisible={onToggleShowApiKey}
          />
        </div>
      </div>
    </div>
  );
}
