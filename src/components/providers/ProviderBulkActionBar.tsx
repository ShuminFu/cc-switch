import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Copy,
  ListMinus,
  ListPlus,
  Loader2,
  MinusCircle,
  PlusCircle,
  Trash2,
  X,
} from "lucide-react";
import type { Provider } from "@/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { BulkAction } from "./useBulkProviderActions";

interface ProviderBulkActionBarProps {
  selected: Provider[];
  /** 选中项里可删除的（不含当前供应商与只读项） */
  deletable: Provider[];
  /** 选中项里可加入 / 移出 live 配置的（累加模式应用，排除 OMO 等特殊项） */
  addableToConfig: Provider[];
  removableFromConfig: Provider[];
  allSelected: boolean;
  canSelectAll: boolean;
  showFailover: boolean;
  showAddToConfig: boolean;
  showRemoveFromConfig: boolean;
  pending: BulkAction | null;
  onToggleSelectAll: () => void;
  onExit: () => void;
  onDelete: (providers: Provider[]) => Promise<void>;
  onAddToFailover: (providers: Provider[]) => Promise<void>;
  onRemoveFromFailover: (providers: Provider[]) => Promise<void>;
  onAddToConfig: (providers: Provider[]) => Promise<void>;
  onRemoveFromConfig: (providers: Provider[]) => Promise<void>;
  onExport: (providers: Provider[]) => Promise<void>;
}

/** 供应商批量操作栏（UX-F4），破坏性操作先确认 */
export function ProviderBulkActionBar({
  selected,
  deletable,
  addableToConfig,
  removableFromConfig,
  allSelected,
  canSelectAll,
  showFailover,
  showAddToConfig,
  showRemoveFromConfig,
  pending,
  onToggleSelectAll,
  onExit,
  onDelete,
  onAddToFailover,
  onRemoveFromFailover,
  onAddToConfig,
  onRemoveFromConfig,
  onExport,
}: ProviderBulkActionBarProps) {
  const { t } = useTranslation();
  const [confirm, setConfirm] = useState<"delete" | "removeFromConfig" | null>(
    null,
  );
  const none = selected.length === 0;
  const busy = pending !== null;
  const icon = (action: BulkAction, Icon: typeof Copy) =>
    pending === action ? (
      <Loader2 className="size-3.5 animate-spin" aria-hidden />
    ) : (
      <Icon className="size-3.5" aria-hidden />
    );
  const skippedDeletes = selected.length - deletable.length;

  return (
    <div
      role="toolbar"
      aria-label={t("providerBulk.toolbarLabel")}
      className="flex flex-wrap items-center gap-2 rounded-md border bg-muted/40 px-3 py-2"
    >
      <Badge variant="outline" className="text-xs" aria-live="polite">
        {t("providerBulk.selectedCount", { count: selected.length })}
      </Badge>
      {canSelectAll && (
        <Button
          variant="ghost"
          size="sm"
          className="h-7 px-2.5 text-xs"
          onClick={onToggleSelectAll}
        >
          {allSelected
            ? t("providerBulk.clearSelection")
            : t("providerBulk.selectAll")}
        </Button>
      )}
      <div className="ml-auto flex flex-wrap items-center gap-1.5">
        {showFailover && (
          <>
            <Button
              variant="outline"
              size="sm"
              className="h-7 gap-1.5 px-2.5 text-xs"
              disabled={none || busy}
              onClick={() => void onAddToFailover(selected)}
            >
              {icon("addToFailover", ListPlus)}
              {t("providerBulk.addToFailover")}
            </Button>
            <Button
              variant="outline"
              size="sm"
              className="h-7 gap-1.5 px-2.5 text-xs"
              disabled={none || busy}
              onClick={() => void onRemoveFromFailover(selected)}
            >
              {icon("removeFromFailover", ListMinus)}
              {t("providerBulk.removeFromFailover")}
            </Button>
          </>
        )}
        {showAddToConfig && (
          <Button
            variant="outline"
            size="sm"
            className="h-7 gap-1.5 px-2.5 text-xs"
            disabled={addableToConfig.length === 0 || busy}
            onClick={() => void onAddToConfig(addableToConfig)}
          >
            {icon("addToConfig", PlusCircle)}
            {t("providerBulk.addToConfig")}
          </Button>
        )}
        {showRemoveFromConfig && (
          <Button
            variant="outline"
            size="sm"
            className="h-7 gap-1.5 px-2.5 text-xs"
            disabled={removableFromConfig.length === 0 || busy}
            onClick={() => setConfirm("removeFromConfig")}
          >
            {icon("removeFromConfig", MinusCircle)}
            {t("providerBulk.removeFromConfig")}
          </Button>
        )}
        <Button
          variant="outline"
          size="sm"
          className="h-7 gap-1.5 px-2.5 text-xs"
          disabled={none || busy}
          onClick={() => void onExport(selected)}
          title={t("providerBulk.exportedHint")}
        >
          {icon("export", Copy)}
          {t("providerBulk.export")}
        </Button>
        <Button
          variant="destructive"
          size="sm"
          className="h-7 gap-1.5 px-2.5 text-xs"
          disabled={deletable.length === 0 || busy}
          onClick={() => setConfirm("delete")}
        >
          {icon("delete", Trash2)}
          {t("providerBulk.delete")}
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className="size-7"
          aria-label={t("providerBulk.exit")}
          title={t("providerBulk.exit")}
          onClick={onExit}
        >
          <X className="size-3.5" aria-hidden />
        </Button>
      </div>

      <ConfirmDialog
        isOpen={confirm === "delete"}
        title={t("providerBulk.confirmDeleteTitle", {
          count: deletable.length,
        })}
        message={[
          t("providerBulk.confirmDeleteMessage", {
            names: deletable.map((p) => p.name).join(", "),
          }),
          skippedDeletes > 0
            ? t("providerBulk.skippedCurrent", { count: skippedDeletes })
            : "",
        ]
          .filter(Boolean)
          .join("\n\n")}
        confirmText={t("providerBulk.delete")}
        onConfirm={async () => {
          await onDelete(deletable);
          setConfirm(null);
        }}
        onCancel={() => setConfirm(null)}
      />
      <ConfirmDialog
        isOpen={confirm === "removeFromConfig"}
        title={t("providerBulk.confirmRemoveTitle", {
          count: removableFromConfig.length,
        })}
        message={t("providerBulk.confirmRemoveMessage", {
          names: removableFromConfig.map((p) => p.name).join(", "),
        })}
        confirmText={t("providerBulk.removeFromConfig")}
        onConfirm={async () => {
          await onRemoveFromConfig(removableFromConfig);
          setConfirm(null);
        }}
        onCancel={() => setConfirm(null)}
      />
    </div>
  );
}
