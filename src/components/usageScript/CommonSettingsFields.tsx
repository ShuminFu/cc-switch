import { toast } from "@/lib/toast";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import type { ScriptFieldProps } from "./modes/CredentialsSection";

/** Timeout and auto-query interval inputs shared by every template. */
export function CommonSettingsFields({
  script,
  updateScript,
}: ScriptFieldProps) {
  const { t } = useTranslation();

  // 🔧 失焦时的验证（严格）- 仅确保有效整数
  const validateTimeout = (value: string): number => {
    const num = Number(value);
    if (isNaN(num) || value.trim() === "") {
      return 10;
    }
    if (!Number.isInteger(num)) {
      toast.warning(t("usageScript.timeoutMustBeInteger"));
    }
    if (num < 0) {
      toast.error(t("usageScript.timeoutCannotBeNegative"));
      return 10;
    }
    return Math.floor(num);
  };

  // 🔧 失焦时的验证（严格）- 自动查询间隔
  const validateAndClampInterval = (value: string): number => {
    const num = Number(value);
    if (isNaN(num) || value.trim() === "") {
      return 0;
    }
    if (!Number.isInteger(num)) {
      toast.warning(t("usageScript.intervalMustBeInteger"));
    }
    if (num < 0) {
      toast.error(t("usageScript.intervalCannotBeNegative"));
      return 0;
    }
    const clamped = Math.max(0, Math.min(1440, Math.floor(num)));
    if (clamped !== num && num > 0) {
      toast.info(
        t("usageScript.intervalAdjusted", { value: clamped }) ||
          `自动查询间隔已调整为 ${clamped} 分钟`,
      );
    }
    return clamped;
  };

  return (
    <div className="grid gap-4 md:grid-cols-2 pt-4 border-t border-white/10">
      {/* 超时时间 */}
      <div className="space-y-2">
        <Label htmlFor="usage-timeout">{t("usageScript.timeoutSeconds")}</Label>
        <Input
          id="usage-timeout"
          type="number"
          min={0}
          value={script.timeout ?? 10}
          onChange={(e) =>
            updateScript({
              timeout:
                e.target.value === ""
                  ? ("" as unknown as number)
                  : Number(e.target.value),
            })
          }
          onBlur={(e) =>
            updateScript({
              timeout: validateTimeout(e.target.value),
            })
          }
          className="border-white/10"
        />
      </div>

      {/* 自动查询间隔 */}
      <div className="space-y-2">
        <Label htmlFor="usage-interval">
          {t("usageScript.autoIntervalMinutes")}
        </Label>
        <Input
          id="usage-interval"
          type="number"
          min={0}
          max={1440}
          value={script.autoQueryInterval ?? script.autoIntervalMinutes ?? 5}
          onChange={(e) =>
            updateScript({
              autoQueryInterval:
                e.target.value === ""
                  ? ("" as unknown as number)
                  : Number(e.target.value),
            })
          }
          onBlur={(e) =>
            updateScript({
              autoQueryInterval: validateAndClampInterval(e.target.value),
            })
          }
          className="border-white/10"
        />
      </div>
    </div>
  );
}
