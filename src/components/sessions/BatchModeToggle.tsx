import { useTranslation } from "react-i18next";
import { CheckSquare } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";

interface BatchModeToggleProps {
  /** 当前是否处于批量管理模式 */
  active: boolean;
  onEnter: () => void;
  onExit: () => void;
}

/** 批量管理开关（REF-22：从 SessionManagerPage 拆出，搜索态与常规态共用） */
export function BatchModeToggle({
  active,
  onEnter,
  onExit,
}: BatchModeToggleProps) {
  const { t } = useTranslation();
  const label = active
    ? t("sessionManager.exitBatchModeTooltip", { defaultValue: "退出批量管理" })
    : t("sessionManager.manageBatchTooltip", { defaultValue: "批量管理" });

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          variant={active ? "secondary" : "ghost"}
          size="icon"
          className={
            active
              ? "size-7 bg-blue-50 text-blue-600 hover:bg-blue-100 dark:bg-blue-950/40 dark:text-blue-300 dark:hover:bg-blue-950/60"
              : "size-7"
          }
          aria-label={label}
          onClick={active ? onExit : onEnter}
        >
          <CheckSquare className="size-3.5" />
        </Button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}
