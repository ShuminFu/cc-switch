import { AlertCircle, AlertTriangle, CheckCircle2, Info } from "lucide-react";
import type { DoctorSeverity } from "@/lib/api/doctor";
import { cn } from "@/lib/utils";

/** Doctor 检查的严重程度图标（红 / 橙 / 蓝 / 绿） */
export function SeverityIcon({
  severity,
  className = "h-4 w-4",
}: {
  severity: DoctorSeverity;
  className?: string;
}) {
  switch (severity) {
    case "error":
      return (
        <AlertCircle className={cn(className, "text-red-500")} aria-hidden />
      );
    case "warning":
      return (
        <AlertTriangle
          className={cn(className, "text-amber-500")}
          aria-hidden
        />
      );
    case "info":
      return <Info className={cn(className, "text-blue-500")} aria-hidden />;
    default:
      return (
        <CheckCircle2
          className={cn(className, "text-emerald-500")}
          aria-hidden
        />
      );
  }
}
