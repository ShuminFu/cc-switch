import { useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useQueries, useQueryClient } from "@tanstack/react-query";
import { settingsApi } from "@/lib/api";
import { doctorApi } from "@/lib/api/doctor";
import type { ToolVersion } from "@/lib/api/bindings/misc";
import { queryKeys } from "@/lib/query/keys";
import { DOCTOR_QUERY_KEY, useDoctorReport } from "@/hooks/useDoctor";
import {
  HEALTH_TOOL_NAMES,
  isToolCheckDue,
  outdatedTools,
  readLastToolCheck,
  summarizeHealth,
  writeLastToolCheck,
} from "@/lib/health";

/** 启动后多久运行首次自检（让启动阶段的其他请求先完成） */
export const STARTUP_CHECK_DELAY_MS = 8_000;
/** Doctor 报告的后台刷新间隔 */
export const DOCTOR_REFRESH_MS = 30 * 60 * 1000;
/** 工具更新检查的首次延迟与"是否到期"轮询间隔 */
export const TOOL_CHECK_DELAY_MS = 30_000;
export const TOOL_CHECK_POLL_MS = 60 * 60 * 1000;

interface HealthMonitorOptions {
  onOpenDoctor: () => void;
  onOpenAbout: () => void;
}

/**
 * App 级健康监视（PLAT-F3 / PLAT-F5 / PLAT-F6）：
 * - 启动后运行一次 Doctor（含启动自检），发现问题时提示一次并可打开 Doctor；
 * - 之后每 30 分钟刷新一次报告；
 * - 每 24 小时检查一次 CLI 工具更新，写入与"关于"页共享的版本缓存，有更新时提示；
 * - 把整体状态（红 / 橙 / 蓝 / 绿）与简短摘要推送到托盘徽标。
 */
export function useHealthMonitor({
  onOpenDoctor,
  onOpenAbout,
}: HealthMonitorOptions) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const handlers = useRef({ onOpenDoctor, onOpenAbout });
  handlers.current = { onOpenDoctor, onOpenAbout };

  // 不在挂载时立即运行：首个检查由下面的定时器触发
  const { data: report } = useDoctorReport({ enabled: false });

  // 只读订阅工具版本缓存（与 useToolVersions 共享 key，不主动请求）
  const toolVersions = useQueries({
    queries: HEALTH_TOOL_NAMES.map((name) => ({
      queryKey: queryKeys.toolVersion(name),
      queryFn: async () => {
        const [v] = await settingsApi.getToolVersions([name]);
        return v ?? null;
      },
      enabled: false,
      gcTime: Infinity,
    })),
    combine: (results) =>
      results.map((r) => r.data as ToolVersion | null | undefined),
  });
  const outdated = useMemo(() => outdatedTools(toolVersions), [toolVersions]);

  // 启动自检 + 定期刷新
  useEffect(() => {
    let cancelled = false;
    const run = async (announce: boolean) => {
      try {
        const next = await queryClient.fetchQuery({
          queryKey: DOCTOR_QUERY_KEY,
          queryFn: () => doctorApi.run(),
          staleTime: 0,
        });
        if (cancelled || !announce) return;
        const problems = next.checks.filter(
          (c) => c.severity === "error" || c.severity === "warning",
        ).length;
        if (problems > 0) {
          toast.warning(t("doctor.startupToast.title", { count: problems }), {
            description: t("doctor.startupToast.description"),
            duration: 15000,
            closeButton: true,
            action: {
              label: t("doctor.open"),
              onClick: () => handlers.current.onOpenDoctor(),
            },
          });
        }
      } catch (error) {
        console.warn("[HealthMonitor] doctor run failed", error);
      }
    };
    const first = setTimeout(() => void run(true), STARTUP_CHECK_DELAY_MS);
    const interval = setInterval(() => void run(false), DOCTOR_REFRESH_MS);
    return () => {
      cancelled = true;
      clearTimeout(first);
      clearInterval(interval);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- 只在挂载时安排
  }, []);

  // 每 24 小时的工具更新检查（PLAT-F5）
  useEffect(() => {
    let cancelled = false;
    const check = async () => {
      if (!isToolCheckDue(readLastToolCheck(), Date.now())) return;
      try {
        const versions = await settingsApi.getToolVersions([
          ...HEALTH_TOOL_NAMES,
        ]);
        if (cancelled) return;
        writeLastToolCheck(Date.now());
        for (const v of versions) {
          queryClient.setQueryData(queryKeys.toolVersion(v.name), v);
        }
        const names = outdatedTools(versions);
        if (names.length > 0) {
          toast.info(t("doctor.toolUpdates.toast", { count: names.length }), {
            description: names.join(", "),
            duration: 15000,
            closeButton: true,
            action: {
              label: t("doctor.toolUpdates.view"),
              onClick: () => handlers.current.onOpenAbout(),
            },
          });
        }
      } catch (error) {
        console.warn("[HealthMonitor] tool update check failed", error);
      }
    };
    const first = setTimeout(() => void check(), TOOL_CHECK_DELAY_MS);
    const interval = setInterval(() => void check(), TOOL_CHECK_POLL_MS);
    return () => {
      cancelled = true;
      clearTimeout(first);
      clearInterval(interval);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- 只在挂载时安排
  }, []);

  // 托盘徽标
  const summary = useMemo(
    () => summarizeHealth(report?.checks, outdated.length),
    [report, outdated.length],
  );
  useEffect(() => {
    if (!report && summary.toolUpdates === 0) return;
    const parts: string[] = [];
    if (summary.problems > 0) {
      parts.push(t("doctor.tray.problems", { count: summary.problems }));
    }
    if (summary.toolUpdates > 0) {
      parts.push(t("doctor.tray.toolUpdates", { count: summary.toolUpdates }));
    }
    void doctorApi
      .setTrayHealth(summary.level, parts.length ? parts.join(" · ") : null)
      .catch(() => {
        // 非 Tauri 环境：忽略
      });
  }, [report, summary, t]);

  return { report, summary, outdatedTools: outdated };
}
