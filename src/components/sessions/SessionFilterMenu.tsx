import { useTranslation } from "react-i18next";
import { Clock } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";

export type TimeRange = "all" | "1d" | "7d" | "30d";
const TIME_RANGES: readonly TimeRange[] = ["all", "1d", "7d", "30d"];

interface SessionFilterMenuProps {
  timeRange: TimeRange;
  onTimeRangeChange: (range: TimeRange) => void;
  hasDirectoryOnly: boolean;
  onHasDirectoryOnlyChange: (value: boolean) => void;
}

/**
 * 会话列表的时间范围 / 仅含目录筛选（REF-22：从 SessionManagerPage 拆出）。
 * 有任何筛选生效时按钮高亮。
 */
export function SessionFilterMenu({
  timeRange,
  onTimeRangeChange,
  hasDirectoryOnly,
  onHasDirectoryOnlyChange,
}: SessionFilterMenuProps) {
  const { t } = useTranslation();
  const active = timeRange !== "all" || hasDirectoryOnly;

  return (
    <DropdownMenu>
      <Tooltip>
        <TooltipTrigger asChild>
          <DropdownMenuTrigger asChild>
            <Button
              aria-label={t("sessionManager.filters.label")}
              variant={active ? "secondary" : "ghost"}
              size="icon"
              className="size-7"
            >
              <Clock className="size-3.5" />
            </Button>
          </DropdownMenuTrigger>
        </TooltipTrigger>
        <TooltipContent>{t("sessionManager.filters.label")}</TooltipContent>
      </Tooltip>
      <DropdownMenuContent align="end">
        <DropdownMenuRadioGroup
          value={timeRange}
          onValueChange={(value) => onTimeRangeChange(value as TimeRange)}
        >
          {TIME_RANGES.map((range) => (
            <DropdownMenuRadioItem key={range} value={range}>
              {t(`sessionManager.filters.range.${range}`)}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
        <DropdownMenuSeparator />
        <DropdownMenuCheckboxItem
          checked={hasDirectoryOnly}
          onCheckedChange={(checked) =>
            onHasDirectoryOnlyChange(Boolean(checked))
          }
        >
          {t("sessionManager.filters.hasDirectory")}
        </DropdownMenuCheckboxItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
