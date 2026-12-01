import React from "react";
import { useTranslation } from "react-i18next";
import { ArrowDown, ArrowUp, Edit3, History, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { Prompt } from "@/lib/api";
import PromptToggle from "./PromptToggle";

interface PromptListItemProps {
  id: string;
  prompt: Prompt;
  onToggle: (id: string, enabled: boolean) => void;
  onEdit: (id: string) => void;
  onHistory?: (id: string) => void;
  onDelete: (id: string) => void;
  /** AG-13: reorder in composition mode. */
  onMoveUp?: () => void;
  onMoveDown?: () => void;
}

const PromptListItem: React.FC<PromptListItemProps> = ({
  id,
  prompt,
  onToggle,
  onEdit,
  onHistory,
  onDelete,
  onMoveUp,
  onMoveDown,
}) => {
  const { t } = useTranslation();

  const enabled = prompt.enabled === true;

  return (
    <div className="group relative h-16 rounded-xl border border-border-default bg-muted/50 p-4 transition-all duration-300 hover:bg-muted hover:border-border-default/80 hover:shadow-sm">
      <div className="flex items-center gap-4 h-full">
        {/* Toggle 开关 */}
        <div className="flex-shrink-0">
          <PromptToggle
            label={prompt.name}
            enabled={enabled}
            onChange={(newEnabled) => onToggle(id, newEnabled)}
          />
        </div>

        <div className="flex-1 min-w-0">
          <h3 className="font-medium text-foreground mb-1 flex items-center gap-2">
            <span className="truncate">{prompt.name}</span>
            {prompt.ownerApp && (
              <span className="shrink-0 rounded bg-primary/10 px-1.5 py-0.5 text-[10px] font-normal text-primary">
                {t("prompts.shared.from", {
                  app: t(`apps.${prompt.ownerApp}`),
                })}
              </span>
            )}
            {!prompt.ownerApp && (prompt.targetApps?.length ?? 0) > 0 && (
              <span className="shrink-0 rounded bg-primary/10 px-1.5 py-0.5 text-[10px] font-normal text-primary">
                {t("prompts.shared.to", {
                  apps: (prompt.targetApps ?? [])
                    .map((a) => t(`apps.${a}`, { defaultValue: a }))
                    .join(", "),
                })}
              </span>
            )}
            {prompt.templated && (
              <span className="shrink-0 rounded bg-muted px-1.5 py-0.5 text-[10px] font-normal text-muted-foreground">
                {t("prompts.variables.badge")}
              </span>
            )}
          </h3>
          {prompt.description && (
            <p className="text-sm text-muted-foreground truncate">
              {prompt.description}
            </p>
          )}
        </div>

        <div className="flex items-center gap-2 flex-shrink-0">
          {onMoveUp && (
            <Button
              type="button"
              variant="ghost"
              size="icon"
              onClick={onMoveUp}
              aria-label={t("prompts.compose.moveUp")}
              title={t("prompts.compose.moveUp")}
            >
              <ArrowUp size={16} />
            </Button>
          )}
          {onMoveDown && (
            <Button
              type="button"
              variant="ghost"
              size="icon"
              onClick={onMoveDown}
              aria-label={t("prompts.compose.moveDown")}
              title={t("prompts.compose.moveDown")}
            >
              <ArrowDown size={16} />
            </Button>
          )}
          <Button
            type="button"
            variant="ghost"
            size="icon"
            onClick={() => onEdit(id)}
            aria-label={t("common.edit")}
            title={t("common.edit")}
          >
            <Edit3 size={16} />
          </Button>
          {onHistory && (
            <Button
              type="button"
              variant="ghost"
              size="icon"
              onClick={() => onHistory(id)}
              aria-label={t("prompts.history.open")}
              title={t("prompts.history.open")}
            >
              <History size={16} />
            </Button>
          )}
          <Button
            type="button"
            variant="ghost"
            size="icon"
            onClick={() => onDelete(id)}
            className="hover:text-red-500 hover:bg-red-100 dark:hover:text-red-400 dark:hover:bg-red-500/10"
            aria-label={t("common.delete")}
            title={t("common.delete")}
          >
            <Trash2 size={16} />
          </Button>
        </div>
      </div>
    </div>
  );
};

export default PromptListItem;
