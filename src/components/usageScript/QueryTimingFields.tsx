import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import type { UsageScript } from "@/types";

interface QueryTimingFieldsProps {
  script: UsageScript;
  onChange: (patch: Partial<UsageScript>) => void;
}

// While typing, an empty field stays empty; blur validates it.
const typedNumber = (value: string) =>
  value === "" ? ("" as unknown as number) : Number(value);

/** Timeout and auto-query interval, validated on blur. */
export function QueryTimingFields({
  script,
  onChange,
}: QueryTimingFieldsProps) {
  const { t } = useTranslation();

  const validateTimeout = (value: string): number => {
    const num = Number(value);
    if (isNaN(num) || value.trim() === "") return 10;
    if (!Number.isInteger(num)) {
      toast.warning(
        t("usageScript.timeoutMustBeInteger") || "超时时间必须为整数",
      );
    }
    if (num < 0) {
      toast.error(
        t("usageScript.timeoutCannotBeNegative") || "超时时间不能为负数",
      );
      return 10;
    }
    return Math.floor(num);
  };

  const validateInterval = (value: string): number => {
    const num = Number(value);
    if (isNaN(num) || value.trim() === "") return 0;
    if (!Number.isInteger(num)) {
      toast.warning(
        t("usageScript.intervalMustBeInteger") || "自动查询间隔必须为整数",
      );
    }
    if (num < 0) {
      toast.error(
        t("usageScript.intervalCannotBeNegative") || "自动查询间隔不能为负数",
      );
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
      <div className="space-y-2">
        <Label htmlFor="usage-timeout">{t("usageScript.timeoutSeconds")}</Label>
        <Input
          id="usage-timeout"
          type="number"
          min={0}
          value={script.timeout ?? 10}
          onChange={(e) => onChange({ timeout: typedNumber(e.target.value) })}
          onBlur={(e) => onChange({ timeout: validateTimeout(e.target.value) })}
          className="border-white/10"
        />
      </div>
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
            onChange({ autoQueryInterval: typedNumber(e.target.value) })
          }
          onBlur={(e) =>
            onChange({ autoQueryInterval: validateInterval(e.target.value) })
          }
          className="border-white/10"
        />
      </div>
    </div>
  );
}
