import { useQuery } from "@tanstack/react-query";
import {
  doctorApi,
  type DoctorCheck,
  type DoctorReport,
} from "@/lib/api/doctor";

export const DOCTOR_QUERY_KEY = ["doctor", "report"] as const;

/** Doctor 报告（UX-F6）：手动刷新或由健康监视器定期刷新；5 分钟内视为新鲜 */
export function useDoctorReport(options?: { enabled?: boolean }) {
  return useQuery<DoctorReport>({
    queryKey: DOCTOR_QUERY_KEY,
    queryFn: () => doctorApi.run(),
    staleTime: 5 * 60 * 1000,
    refetchOnWindowFocus: false,
    retry: false,
    enabled: options?.enabled ?? true,
  });
}

/** 需要关注的检查（警告与错误） */
export function problemChecks(checks: readonly DoctorCheck[]): DoctorCheck[] {
  return checks.filter(
    (c) => c.severity === "warning" || c.severity === "error",
  );
}

const SEVERITY_ORDER = { error: 0, warning: 1, info: 2, ok: 3 } as const;

/** 严重程度从高到低，同级保持原顺序 */
export function sortChecks(checks: readonly DoctorCheck[]): DoctorCheck[] {
  return [...checks].sort(
    (a, b) => SEVERITY_ORDER[a.severity] - SEVERITY_ORDER[b.severity],
  );
}
