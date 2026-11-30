import { useTranslation } from "react-i18next";
import { ChevronsDownUp, List, ListTree } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@/components/ui/select";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import type { SessionListViewMode } from "./useSessionListPrefs";

interface ListViewModeControlsProps {
  mode: SessionListViewMode;
  onModeChange: (mode: SessionListViewMode) => void;
  /** 分组模式下「全部收起」 */
  onCollapseAll: () => void;
}

/** 会话列表的查看方式切换与「全部收起」（REF-22：从 SessionManagerPage 拆出） */
export function ListViewModeControls({
  mode,
  onModeChange,
  onCollapseAll,
}: ListViewModeControlsProps) {
  const { t } = useTranslation();
  const viewModeTooltip = t("sessionManager.viewModeTooltip", {
    defaultValue: "查看方式",
  });
  const flatLabel = t("sessionManager.viewModeFlat", { defaultValue: "列表" });
  const groupedLabel = t("sessionManager.viewModeGrouped", {
    defaultValue: "分类",
  });
  const collapseAllLabel = t("sessionManager.collapseAllGroups", {
    defaultValue: "全部收起",
  });

  return (
    <>
      <Select
        value={mode}
        onValueChange={(value) => onModeChange(value as SessionListViewMode)}
      >
        <Tooltip>
          <TooltipTrigger asChild>
            <SelectTrigger
              className="size-7 p-0 justify-center border-0 bg-transparent hover:bg-muted"
              aria-label={viewModeTooltip}
            >
              <span className="sr-only">{viewModeTooltip}</span>
              {mode === "grouped" ? (
                <ListTree className="size-3.5" />
              ) : (
                <List className="size-3.5" />
              )}
            </SelectTrigger>
          </TooltipTrigger>
          <TooltipContent>
            {mode === "grouped" ? groupedLabel : flatLabel}
          </TooltipContent>
        </Tooltip>
        <SelectContent className="w-40">
          <SelectItem value="flat">
            <div className="flex items-center gap-2">
              <List className="size-3.5" />
              <span>{flatLabel}</span>
            </div>
          </SelectItem>
          <SelectItem value="grouped">
            <div className="flex items-center gap-2">
              <ListTree className="size-3.5" />
              <span>{groupedLabel}</span>
            </div>
          </SelectItem>
        </SelectContent>
      </Select>
      {mode === "grouped" && (
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              variant="ghost"
              size="icon"
              className="size-7"
              aria-label={collapseAllLabel}
              onClick={onCollapseAll}
            >
              <ChevronsDownUp className="size-3.5" />
            </Button>
          </TooltipTrigger>
          <TooltipContent>{collapseAllLabel}</TooltipContent>
        </Tooltip>
      )}
    </>
  );
}
