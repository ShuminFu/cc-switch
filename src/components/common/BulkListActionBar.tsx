import { useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckCircle2, Loader2, MinusCircle, Trash2, X } from "lucide-react";
import type { AppId } from "@/lib/api/types";
import { getAppLabel } from "@/config/appConfig";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { BulkListAction } from "@/hooks/useBulkListActions";

interface BulkListActionBarProps {
  /** i18n namespace for the delete wording: `mcp` (delete) or `skills` (uninstall). */
  kind: "mcp" | "skills";
  selectedNames: string[];
  appIds: AppId[];
  allSelected: boolean;
  pending: BulkListAction | null;
  onToggleSelectAll: () => void;
  onExit: () => void;
  onSetApp: (app: AppId, enabled: boolean) => Promise<void>;
  onDelete: () => Promise<void>;
}

/**
 * Bulk toolbar for the MCP and skills lists (UX-F4): enable / disable the
 * selection in one app, and delete (confirmed, listing the names).
 */
export function BulkListActionBar({
  kind,
  selectedNames,
  appIds,
  allSelected,
  pending,
  onToggleSelectAll,
  onExit,
  onSetApp,
  onDelete,
}: BulkListActionBarProps) {
  const { t } = useTranslation();
  const [app, setApp] = useState<AppId>(appIds[0]);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const none = selectedNames.length === 0;
  const busy = pending !== null;
  const icon = (action: BulkListAction, Icon: typeof Trash2) =>
    pending === action ? (
      <Loader2 className="size-3.5 animate-spin" aria-hidden />
    ) : (
      <Icon className="size-3.5" aria-hidden />
    );

  return (
    <div
      role="toolbar"
      aria-label={t("bulkList.toolbarLabel")}
      className="mb-2 flex flex-wrap items-center gap-2 rounded-md border bg-muted/40 px-3 py-2"
    >
      <Badge variant="outline" className="text-xs" aria-live="polite">
        {t("bulkList.selectedCount", { count: selectedNames.length })}
      </Badge>
      <Button
        variant="ghost"
        size="sm"
        className="h-7 px-2.5 text-xs"
        onClick={onToggleSelectAll}
      >
        {allSelected ? t("bulkList.clearSelection") : t("bulkList.selectAll")}
      </Button>
      <div className="ml-auto flex flex-wrap items-center gap-1.5">
        <select
          aria-label={t("bulkList.appLabel")}
          className="h-7 rounded-md border border-input bg-background px-2 text-xs"
          value={app}
          onChange={(e) => setApp(e.target.value as AppId)}
        >
          {appIds.map((id) => (
            <option key={id} value={id}>
              {getAppLabel(id)}
            </option>
          ))}
        </select>
        <Button
          variant="outline"
          size="sm"
          className="h-7 gap-1.5 px-2.5 text-xs"
          disabled={none || busy}
          onClick={() => void onSetApp(app, true)}
        >
          {icon("enable", CheckCircle2)}
          {t("bulkList.enable")}
        </Button>
        <Button
          variant="outline"
          size="sm"
          className="h-7 gap-1.5 px-2.5 text-xs"
          disabled={none || busy}
          onClick={() => void onSetApp(app, false)}
        >
          {icon("disable", MinusCircle)}
          {t("bulkList.disable")}
        </Button>
        <Button
          variant="destructive"
          size="sm"
          className="h-7 gap-1.5 px-2.5 text-xs"
          disabled={none || busy}
          onClick={() => setConfirmOpen(true)}
        >
          {icon("delete", Trash2)}
          {t(`bulkList.${kind}.delete`)}
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className="size-7"
          aria-label={t("bulkList.exit")}
          title={t("bulkList.exit")}
          onClick={onExit}
        >
          <X className="size-3.5" aria-hidden />
        </Button>
      </div>

      <ConfirmDialog
        isOpen={confirmOpen}
        title={t(`bulkList.${kind}.confirmDeleteTitle`, {
          count: selectedNames.length,
        })}
        message={t(`bulkList.${kind}.confirmDeleteMessage`, {
          names: selectedNames.join(", "),
        })}
        confirmText={t(`bulkList.${kind}.delete`)}
        variant="destructive"
        zIndex="top"
        onConfirm={async () => {
          await onDelete();
          setConfirmOpen(false);
        }}
        onCancel={() => setConfirmOpen(false)}
      />
    </div>
  );
}
