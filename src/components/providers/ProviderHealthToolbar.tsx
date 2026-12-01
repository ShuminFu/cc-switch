import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ArrowDownWideNarrow, Loader2, Radar } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { ReachabilityResult } from "@/lib/api/connectivity-check";

/** 同时进行的连通性检测数 */
const CONCURRENCY = 3;

export interface TestTarget {
  id: string;
  name: string;
}

/** 以有限并发执行 worker，结果按输入顺序返回 */
export async function runWithConcurrency<T, R>(
  items: T[],
  limit: number,
  worker: (item: T) => Promise<R>,
): Promise<R[]> {
  const results: R[] = new Array<R>(items.length);
  let next = 0;
  const lanes = Array.from(
    { length: Math.max(0, Math.min(limit, items.length)) },
    async () => {
      while (next < items.length) {
        const i = next++;
        results[i] = await worker(items[i]);
      }
    },
  );
  await Promise.all(lanes);
  return results;
}

/**
 * 供应商列表的健康工具条（UX-F3）：一键检测全部、按健康度排序。
 * 检测只做连通性探测（不发真实模型请求）。
 */
export function ProviderHealthToolbar({
  targets,
  check,
  sortByHealth,
  onSortByHealthChange,
}: {
  targets: TestTarget[];
  check: (
    id: string,
    name: string,
    options?: { silent?: boolean },
  ) => Promise<ReachabilityResult | null>;
  sortByHealth: boolean;
  onSortByHealthChange: (value: boolean) => void;
}) {
  const { t } = useTranslation();
  const [running, setRunning] = useState(false);

  const testAll = async () => {
    setRunning(true);
    try {
      const results = await runWithConcurrency(targets, CONCURRENCY, (p) =>
        check(p.id, p.name, { silent: true }),
      );
      const ok = results.filter((r) => r?.status === "operational").length;
      const slow = results.filter((r) => r?.status === "degraded").length;
      const failed = results.length - ok - slow;
      const message = t("providerHealth.testAllDone", {
        total: results.length,
        ok,
        slow,
        failed,
      });
      if (failed > 0) toast.warning(message, { closeButton: true });
      else toast.success(message, { closeButton: true });
    } finally {
      setRunning(false);
    }
  };

  return (
    <div
      className="flex items-center justify-end gap-2"
      data-testid="provider-health-toolbar"
    >
      <Button
        size="sm"
        variant="ghost"
        className="h-7 text-xs"
        disabled={running || targets.length === 0}
        onClick={() => void testAll()}
      >
        {running ? (
          <Loader2 className="mr-1 h-3.5 w-3.5 animate-spin" />
        ) : (
          <Radar className="mr-1 h-3.5 w-3.5" />
        )}
        {t("providerHealth.testAll")}
      </Button>
      <Button
        size="sm"
        variant={sortByHealth ? "secondary" : "ghost"}
        className="h-7 text-xs"
        aria-pressed={sortByHealth}
        onClick={() => onSortByHealthChange(!sortByHealth)}
        title={t("providerHealth.sortHint")}
      >
        <ArrowDownWideNarrow className="mr-1 h-3.5 w-3.5" />
        {t("providerHealth.sortByHealth")}
      </Button>
    </div>
  );
}
