import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Clock, FileText, FolderOpen } from "lucide-react";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import type { SessionMeta } from "@/types";
import { cn } from "@/lib/utils";
import { formatTimestamp, getBaseName } from "./utils";

interface SessionMetaRowProps {
  session: Pick<
    SessionMeta,
    "lastActiveAt" | "createdAt" | "projectDir" | "sourcePath"
  >;
  /** 复制文本并提示（成功提示文案由调用方传入） */
  onCopy: (text: string, successMessage: string) => void;
}

/** 点击复制完整路径；悬停显示完整路径 */
function CopyPathButton({
  path,
  icon,
  mono,
  onCopy,
}: {
  path: string;
  icon: ReactNode;
  mono?: boolean;
  onCopy: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          onClick={onCopy}
          className="flex items-center gap-1 hover:text-foreground transition-colors"
        >
          {icon}
          <span className={cn("truncate max-w-[200px]", mono && "font-mono")}>
            {getBaseName(path)}
          </span>
        </button>
      </TooltipTrigger>
      <TooltipContent side="bottom" className="max-w-xs">
        <p className="font-mono text-xs break-all">{path}</p>
        <p className="text-muted-foreground mt-1">
          {t("sessionManager.clickToCopyPath")}
        </p>
      </TooltipContent>
    </Tooltip>
  );
}

/** 会话详情头部的元信息：最后活跃时间、项目目录、会话文件（REF-22） */
export function SessionMetaRow({ session, onCopy }: SessionMetaRowProps) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
      <div className="flex items-center gap-1">
        <Clock className="size-3" />
        <span>
          {formatTimestamp(
            session.lastActiveAt ?? session.createdAt ?? undefined,
          )}
        </span>
      </div>
      {session.projectDir && (
        <CopyPathButton
          path={session.projectDir}
          icon={<FolderOpen className="size-3" />}
          onCopy={() =>
            onCopy(session.projectDir!, t("sessionManager.projectDirCopied"))
          }
        />
      )}
      {session.sourcePath && (
        <CopyPathButton
          path={session.sourcePath}
          icon={<FileText className="size-3 shrink-0" />}
          mono
          onCopy={() =>
            onCopy(session.sourcePath!, t("sessionManager.sourcePathCopied"))
          }
        />
      )}
    </div>
  );
}
