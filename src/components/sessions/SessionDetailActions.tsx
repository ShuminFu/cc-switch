import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Download,
  Eye,
  EyeOff,
  Pin,
  PinOff,
  Play,
  Tag,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import type { SessionAnnotation } from "@/lib/api/sessions";
import type { SessionMeta } from "@/types";

export type SessionExportFormat = "markdown" | "jsonl";
export type SessionExportTarget = "file" | "clipboard";

interface SessionDetailActionsProps {
  session: SessionMeta;
  annotation?: SessionAnnotation;
  maskSecrets: boolean;
  isDeleting: boolean;
  onTogglePin: () => void;
  onSaveTags: (tags: string[]) => void;
  onFilterByTag: (tag: string) => void;
  onToggleMask: () => void;
  onExport: (format: SessionExportFormat, target: SessionExportTarget) => void;
  onResume: () => void;
  onDelete: () => void;
}

/**
 * 会话详情头部右侧的操作按钮组（REF-22）：置顶、标签、屏幕脱敏、导出、恢复、删除。
 */
export function SessionDetailActions({
  session,
  annotation,
  maskSecrets,
  isDeleting,
  onTogglePin,
  onSaveTags,
  onFilterByTag,
  onToggleMask,
  onExport,
  onResume,
  onDelete,
}: SessionDetailActionsProps) {
  const { t } = useTranslation();
  const [tagDraft, setTagDraft] = useState("");

  return (
    <div className="flex items-center gap-2 shrink-0">
      {
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              size="sm"
              className="gap-1.5"
              onClick={() => onResume()}
              disabled={!session.resumeCommand}
            >
              <Play className="size-3.5" />
              <span className="hidden sm:inline">
                {t("sessionManager.resume", {
                  defaultValue: "恢复会话",
                })}
              </span>
            </Button>
          </TooltipTrigger>
          <TooltipContent>
            {session.resumeCommand
              ? t("sessionManager.resumeTooltip", {
                  defaultValue: "在终端中恢复此会话",
                })
              : t("sessionManager.noResumeCommand", {
                  defaultValue: "此会话无法恢复",
                })}
          </TooltipContent>
        </Tooltip>
      }
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            size="sm"
            variant="outline"
            className="px-2"
            disabled={!session.sourcePath}
            aria-pressed={Boolean(annotation?.pinned)}
            aria-label={
              annotation?.pinned
                ? t("sessionManager.annotations.unpin")
                : t("sessionManager.annotations.pin")
            }
            onClick={() => onTogglePin()}
          >
            {annotation?.pinned ? (
              <PinOff className="size-3.5" />
            ) : (
              <Pin className="size-3.5" />
            )}
          </Button>
        </TooltipTrigger>
        <TooltipContent>
          {annotation?.pinned
            ? t("sessionManager.annotations.unpin")
            : t("sessionManager.annotations.pin")}
        </TooltipContent>
      </Tooltip>
      <Popover
        onOpenChange={(open) => {
          if (open) {
            setTagDraft((annotation?.tags ?? []).join(", "));
          }
        }}
      >
        <PopoverTrigger asChild>
          <Button
            size="sm"
            variant="outline"
            className="px-2"
            disabled={!session.sourcePath}
            aria-label={t("sessionManager.annotations.editTags")}
            title={t("sessionManager.annotations.editTags")}
          >
            <Tag className="size-3.5" />
          </Button>
        </PopoverTrigger>
        <PopoverContent align="end" className="w-72 space-y-2">
          <p className="text-xs text-muted-foreground">
            {t("sessionManager.annotations.tagsHint")}
          </p>
          <form
            className="flex gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              onSaveTags(
                tagDraft
                  .split(/[,，]/)
                  .map((tag) => tag.trim())
                  .filter(Boolean),
              );
            }}
          >
            <Input
              value={tagDraft}
              onChange={(event) => setTagDraft(event.target.value)}
              placeholder={t("sessionManager.annotations.tagsPlaceholder")}
              className="h-8 text-sm"
            />
            <Button type="submit" size="sm">
              {t("common.save")}
            </Button>
          </form>
          {(annotation?.tags ?? []).length > 0 && (
            <div className="flex flex-wrap gap-1">
              {annotation!.tags.map((tag) => (
                <button
                  key={tag}
                  type="button"
                  className="rounded bg-muted px-1.5 py-0.5 text-xs hover:bg-muted/70"
                  onClick={() => onFilterByTag(tag)}
                  title={t("sessionManager.annotations.filterByTag")}
                >
                  #{tag}
                </button>
              ))}
            </div>
          )}
        </PopoverContent>
      </Popover>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            size="sm"
            variant={maskSecrets ? "secondary" : "outline"}
            className="px-2"
            aria-pressed={maskSecrets}
            aria-label={t("sessionManager.mask.toggle")}
            onClick={onToggleMask}
          >
            {maskSecrets ? (
              <EyeOff className="size-3.5" />
            ) : (
              <Eye className="size-3.5" />
            )}
          </Button>
        </TooltipTrigger>
        <TooltipContent>
          {maskSecrets
            ? t("sessionManager.mask.on")
            : t("sessionManager.mask.off")}
        </TooltipContent>
      </Tooltip>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            size="sm"
            variant="outline"
            className="gap-1.5"
            disabled={!session.sourcePath}
            title={t("sessionManager.export.maskHint")}
          >
            <Download className="size-3.5" />
            <span className="hidden sm:inline">
              {t("sessionManager.export.button")}
            </span>
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem onSelect={() => onExport("markdown", "file")}>
            {t("sessionManager.export.markdown")}
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={() => onExport("jsonl", "file")}>
            {t("sessionManager.export.jsonl")}
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={() => onExport("markdown", "clipboard")}>
            {t("sessionManager.export.copyMarkdown")}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            size="sm"
            variant="destructive"
            className="gap-1.5"
            onClick={() => onDelete()}
            disabled={!session.sourcePath || isDeleting}
          >
            <Trash2 className="size-3.5" />
            <span className="hidden sm:inline">
              {isDeleting
                ? t("sessionManager.deleting", {
                    defaultValue: "删除中...",
                  })
                : t("sessionManager.delete", {
                    defaultValue: "删除会话",
                  })}
            </span>
          </Button>
        </TooltipTrigger>
        <TooltipContent>
          {t("sessionManager.deleteTooltip", {
            defaultValue: "永久删除此本地会话记录",
          })}
        </TooltipContent>
      </Tooltip>
    </div>
  );
}
