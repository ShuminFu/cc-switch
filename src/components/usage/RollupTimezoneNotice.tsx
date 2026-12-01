import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Info } from "lucide-react";
import { usageApi } from "@/lib/api/usage";
import { usageKeys } from "@/lib/query/usage";

/** `+480` → `UTC+08:00` */
export function formatUtcOffset(minutes: number): string {
  const sign = minutes < 0 ? "-" : "+";
  const abs = Math.abs(minutes);
  const h = String(Math.floor(abs / 60)).padStart(2, "0");
  const m = String(abs % 60).padStart(2, "0");
  return `UTC${sign}${h}:${m}`;
}

/**
 * 日汇总按汇总时的本地日期分桶（USE-22）：时区变化后，较早的日期仍按当时的时区
 * 计算，无法重新拆分。检测到这种情况时给出说明。
 */
export function RollupTimezoneNotice() {
  const { t } = useTranslation();
  const { data } = useQuery({
    queryKey: usageKeys.rollupTimezone,
    queryFn: () => usageApi.getRollupTimezoneInfo(),
    staleTime: 10 * 60 * 1000,
    // REF-03 focus budget: a timezone change is rare and only affects this
    // notice; it is re-read when the dashboard is opened again.
    refetchOnWindowFocus: false,
  });
  if (!data?.mismatched) return null;
  const others = data.rollupOffsetsMinutes
    .filter((o) => o !== data.currentOffsetMinutes)
    .map(formatUtcOffset)
    .join(", ");
  return (
    <div className="flex items-start gap-2 rounded-md border border-border/50 bg-muted/30 px-3 py-2 text-xs text-muted-foreground">
      <Info className="mt-0.5 h-3.5 w-3.5 shrink-0" />
      <span>
        {t("usage.rollupTimezoneNotice", {
          offsets: others,
          current: formatUtcOffset(data.currentOffsetMinutes),
        })}
      </span>
    </div>
  );
}
