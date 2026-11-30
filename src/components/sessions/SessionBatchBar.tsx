import { useTranslation } from "react-i18next";
import { Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import type { SessionSelection } from "./useSessionSelection";

/** Selection summary and bulk actions shown while in batch mode. */
export function SessionBatchBar({
  selection,
  onBatchDelete,
  isDeleting,
  isBatchDeleting,
}: {
  selection: SessionSelection;
  onBatchDelete: () => void;
  isDeleting: boolean;
  isBatchDeleting: boolean;
}) {
  const { t } = useTranslation();
  return (
    <div className="grid gap-3 rounded-md border bg-muted/40 px-3 py-2.5">
      <div className="flex items-center gap-2 text-xs text-muted-foreground">
        <Badge variant="outline" className="text-xs">
          {t("sessionManager.selectedCount", {
            count: selection.selectedDeletableSessions.length,
          })}
        </Badge>
        <span className="truncate">{t("sessionManager.batchModeHint")}</span>
      </div>
      <div className="grid gap-3 min-[520px]:grid-cols-[minmax(0,1fr)_auto] min-[520px]:items-center">
        <div className="flex flex-wrap items-center gap-2">
          {selection.deletableFilteredSessions.length > 0 && (
            <Button
              variant="ghost"
              size="sm"
              className="h-7 px-2.5 text-xs whitespace-nowrap"
              onClick={selection.toggleSelectAll}
            >
              {selection.allFilteredSelected
                ? t("sessionManager.clearFilteredSelection")
                : t("sessionManager.selectAllFiltered")}
            </Button>
          )}
          <Button
            variant="ghost"
            size="sm"
            className="h-7 px-2.5 text-xs whitespace-nowrap"
            onClick={selection.clearSelection}
          >
            {t("sessionManager.clearSelection")}
          </Button>
        </div>
        <Button
          variant="destructive"
          size="sm"
          className="h-7 gap-1.5 px-2.5 whitespace-nowrap justify-self-start min-[520px]:justify-self-end"
          onClick={onBatchDelete}
          disabled={
            isDeleting || selection.selectedDeletableSessions.length === 0
          }
        >
          <Trash2 className="size-3.5" />
          <span className="text-xs">
            {isBatchDeleting
              ? t("sessionManager.batchDeleting")
              : t("sessionManager.deleteSelected")}
          </span>
        </Button>
      </div>
    </div>
  );
}
