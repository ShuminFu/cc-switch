import { useTranslation } from "react-i18next";
import { Copy } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";

interface ResumeCommandPreviewProps {
  /** 展示的命令（已套用用户的恢复模板） */
  display: string | null | undefined;
  /** 复制的命令：模板结果为空时回退为会话原始恢复命令 */
  copyValue: string;
  onCopy: (command: string) => void;
}

/** 会话详情头部的恢复命令预览与复制（REF-22：从 SessionManagerPage 拆出） */
export function ResumeCommandPreview({
  display,
  copyValue,
  onCopy,
}: ResumeCommandPreviewProps) {
  const { t } = useTranslation();
  return (
    <div className="mt-3 flex items-center gap-2">
      <div className="flex-1 rounded-md bg-muted/60 px-3 py-1.5 font-mono text-xs text-muted-foreground truncate">
        {display}
      </div>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            aria-label={t("a11y.copy")}
            variant="ghost"
            size="icon"
            className="size-7 shrink-0"
            onClick={() => onCopy(copyValue)}
          >
            <Copy className="size-3.5" />
          </Button>
        </TooltipTrigger>
        <TooltipContent>
          {t("sessionManager.copyCommand", { defaultValue: "复制命令" })}
        </TooltipContent>
      </Tooltip>
    </div>
  );
}
