import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { clampAutoQueryInterval } from "@/lib/usageAutoQuery";

/** On-blur validators for the timeout and interval inputs (toast on adjustments). */
export function useUsageScriptValidators() {
  const { t } = useTranslation();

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
    const clamped = clampAutoQueryInterval(num);
    if (clamped !== num && num > 0) {
      toast.info(t("usageScript.intervalAdjusted", { value: clamped }));
    }
    return clamped;
  };

  return { validateTimeout, validateAndClampInterval };
}
