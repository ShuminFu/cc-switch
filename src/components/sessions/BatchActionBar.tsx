import { useTranslation } from "react-i18next";
import { Download, Trash2 } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";

interface BatchActionBarProps {
  selectedCount: number;
  /** 当前筛选结果中有可删除的会话时才显示「全选当前」 */
  canSelectAll: boolean;
  allSelected: boolean;
  onToggleSelectAll: () => void;
  onClearSelection: () => void;
  onExport: () => void;
  onDelete: () => void;
  isDeleting: boolean;
  isBatchDeleting: boolean;
}

/** 批量管理模式下的操作栏（REF-22：从 SessionManagerPage 拆出） */
export function BatchActionBar({
  selectedCount,
  canSelectAll,
  allSelected,
  onToggleSelectAll,
  onClearSelection,
  onExport,
  onDelete,
  isDeleting,
  isBatchDeleting,
}: BatchActionBarProps) {
  const { t } = useTranslation();
  const nothingSelected = selectedCount === 0;

  return (
    <div className="grid gap-3 rounded-md border bg-muted/40 px-3 py-2.5">
      <div className="flex items-center gap-2 text-xs text-muted-foreground">
        <Badge variant="outline" className="text-xs">
          {t("sessionManager.selectedCount", {
            defaultValue: "已选 {{count}} 项",
            count: selectedCount,
          })}
        </Badge>
        <span className="truncate">
          {t("sessionManager.batchModeHint", {
            defaultValue: "勾选要删除的会话",
          })}
        </span>
      </div>
      <div className="grid gap-3 min-[520px]:grid-cols-[minmax(0,1fr)_auto] min-[520px]:items-center">
        <div className="flex flex-wrap items-center gap-2">
          {canSelectAll && (
            <Button
              variant="ghost"
              size="sm"
              className="h-7 px-2.5 text-xs whitespace-nowrap"
              onClick={onToggleSelectAll}
            >
              {allSelected
                ? t("sessionManager.clearFilteredSelection", {
                    defaultValue: "取消全选",
                  })
                : t("sessionManager.selectAllFiltered", {
                    defaultValue: "全选当前",
                  })}
            </Button>
          )}
          <Button
            variant="ghost"
            size="sm"
            className="h-7 px-2.5 text-xs whitespace-nowrap"
            onClick={onClearSelection}
          >
            {t("sessionManager.clearSelection", { defaultValue: "清空已选" })}
          </Button>
        </div>
        <Button
          variant="outline"
          size="sm"
          className="h-7 gap-1.5 px-2.5 whitespace-nowrap"
          onClick={onExport}
          disabled={nothingSelected}
          title={t("sessionManager.export.maskHint")}
        >
          <Download className="size-3.5" />
          <span className="text-xs">{t("sessionManager.export.selected")}</span>
        </Button>
        <Button
          variant="destructive"
          size="sm"
          className="h-7 gap-1.5 px-2.5 whitespace-nowrap justify-self-start min-[520px]:justify-self-end"
          onClick={onDelete}
          disabled={isDeleting || nothingSelected}
        >
          <Trash2 className="size-3.5" />
          <span className="text-xs">
            {isBatchDeleting
              ? t("sessionManager.batchDeleting", { defaultValue: "删除中..." })
              : t("sessionManager.deleteSelected", {
                  defaultValue: "批量删除",
                })}
          </span>
        </Button>
      </div>
    </div>
  );
}
