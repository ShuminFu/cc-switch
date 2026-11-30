import { useState } from "react";
import { useTranslation } from "react-i18next";
import { HardDrive } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { sessionsApi } from "@/lib/api";
import { getProviderLabel } from "./utils";

type DiskUsageRow = { providerId: string; sessions: number; bytes: number };

/** 字节数 → KB / MB / GB（最少显示 1 KB） */
export const formatSessionStorageSize = (bytes: number) =>
  bytes >= 1024 * 1024 * 1024
    ? `${(bytes / 1024 ** 3).toFixed(1)} GB`
    : bytes >= 1024 * 1024
      ? `${(bytes / 1024 ** 2).toFixed(1)} MB`
      : `${Math.max(1, Math.round(bytes / 1024))} KB`;

interface SessionStorageMenuProps {
  /** 选中「早于 N 天」的会话（进入批量删除） */
  onSelectOlderThan: (days: number) => void;
}

/**
 * 会话存储占用菜单（REF-22：从 SessionManagerPage 拆出）。
 * 每次打开时重新读取各应用的会话数与磁盘占用；读取失败显示为空列表。
 */
export function SessionStorageMenu({
  onSelectOlderThan,
}: SessionStorageMenuProps) {
  const { t } = useTranslation();
  const [diskUsage, setDiskUsage] = useState<DiskUsageRow[] | null>(null);
  const loadDiskUsage = () => {
    sessionsApi
      .diskUsage()
      .then(setDiskUsage)
      .catch(() => setDiskUsage([]));
  };

  return (
    <DropdownMenu onOpenChange={(open) => open && loadDiskUsage()}>
      <Tooltip>
        <TooltipTrigger asChild>
          <DropdownMenuTrigger asChild>
            <Button
              aria-label={t("sessionManager.storage.label")}
              variant="ghost"
              size="icon"
              className="size-7"
            >
              <HardDrive className="size-3.5" />
            </Button>
          </DropdownMenuTrigger>
        </TooltipTrigger>
        <TooltipContent>{t("sessionManager.storage.label")}</TooltipContent>
      </Tooltip>
      <DropdownMenuContent align="end" className="w-60">
        {diskUsage === null ? (
          <div className="px-2 py-1.5 text-xs text-muted-foreground">
            {t("common.loading")}
          </div>
        ) : (
          diskUsage.map((row) => (
            <div
              key={row.providerId}
              className="flex items-center justify-between px-2 py-1 text-xs"
            >
              <span>{getProviderLabel(row.providerId, t)}</span>
              <span className="tabular-nums text-muted-foreground">
                {row.sessions} · {formatSessionStorageSize(row.bytes)}
              </span>
            </div>
          ))
        )}
        <DropdownMenuSeparator />
        {[30, 90, 180].map((days) => (
          <DropdownMenuItem key={days} onSelect={() => onSelectOlderThan(days)}>
            {t("sessionManager.storage.selectOlder", { days })}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
