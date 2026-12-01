import React, { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { FileText } from "lucide-react";
import { type AppId } from "@/lib/api";
import { usePromptActions } from "@/hooks/usePromptActions";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import PromptListItem from "./PromptListItem";
import PromptFormPanel from "./PromptFormPanel";
import { ConfirmDialog } from "../ConfirmDialog";
import { QueryError, hasBlockingError } from "@/components/common/QueryState";
import { ListToolbar } from "@/components/common/ListToolbar";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { useListControls } from "@/hooks/useListControls";
import type { Prompt } from "@/lib/api";

const promptEntryId = ([id]: [string, Prompt]) => id;
/** Text a prompt is found by (UX-07). */
const promptSearchFields = ([id, prompt]: [string, Prompt]) => [
  id,
  prompt.name,
  prompt.description,
  prompt.content,
];

interface PromptPanelProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  appId: AppId;
}

export interface PromptPanelHandle {
  openAdd: () => void;
}

const PromptPanel = React.forwardRef<PromptPanelHandle, PromptPanelProps>(
  ({ open, appId }, ref) => {
    const { t } = useTranslation();
    const [isFormOpen, setIsFormOpen] = useState(false);
    const [editingId, setEditingId] = useState<string | null>(null);
    const [confirmDialog, setConfirmDialog] = useState<{
      isOpen: boolean;
      titleKey: string;
      messageKey: string;
      messageParams?: Record<string, unknown>;
      onConfirm: () => void;
    } | null>(null);

    const {
      prompts,
      loading,
      query: promptsQuery,
      reload,
      savePrompt,
      deletePrompt,
      deletePromptQuiet,
      toggleEnabled,
    } = usePromptActions(appId, open);

    // Opening the panel shows fresh data (the file may have been edited)
    useEffect(() => {
      if (open) void reload();
    }, [open, reload]);

    // 应用项目 Profile 会切换激活的 prompt；deep-link 导入则直接 invalidate
    // queryKeys.prompts（REF-27：不再使用 window CustomEvent）
    useTauriEvent("profile-applied", reload);

    const handleAdd = () => {
      setEditingId(null);
      setIsFormOpen(true);
    };

    React.useImperativeHandle(ref, () => ({
      openAdd: handleAdd,
    }));

    const handleEdit = (id: string) => {
      setEditingId(id);
      setIsFormOpen(true);
    };

    const handleDelete = (id: string) => {
      const prompt = prompts[id];
      setConfirmDialog({
        isOpen: true,
        titleKey: "prompts.confirm.deleteTitle",
        messageKey: "prompts.confirm.deleteMessage",
        messageParams: { name: prompt?.name },
        onConfirm: async () => {
          try {
            await deletePrompt(id);
            setConfirmDialog(null);
          } catch (e) {
            // Error handled by hook
          }
        },
      });
    };

    const promptEntries = useMemo(() => Object.entries(prompts), [prompts]);

    const enabledPrompt = promptEntries.find(([_, p]) => p.enabled);

    // UX-07: search + bulk disable / delete (one prompt is active at a time,
    // so there is no bulk enable)
    const list = useListControls(
      promptEntries,
      promptEntryId,
      promptSearchFields,
    );
    const selectedEnabled = list.selection.selectedIds.filter(
      (id) => prompts[id]?.enabled,
    );
    const handleBulkDisable = () =>
      list.runBulk(selectedEnabled, (id) => toggleEnabled(id, false));
    const handleBulkDelete = () => {
      const ids = list.selection.selectedIds;
      setConfirmDialog({
        isOpen: true,
        titleKey: "list.confirmBulkDeleteTitle",
        messageKey: "list.confirmBulkDelete",
        messageParams: { count: ids.length },
        onConfirm: async () => {
          setConfirmDialog(null);
          await list.runBulk(ids, deletePromptQuiet);
          list.selection.clear();
          await reload();
        },
      });
    };

    return (
      <div className="flex flex-col flex-1 min-h-0 px-6">
        <div className="shrink-0 py-4 glass rounded-xl border border-white/10 mb-4 px-6">
          <div className="text-sm text-muted-foreground">
            {t("prompts.count", { count: promptEntries.length })} ·{" "}
            {enabledPrompt
              ? t("prompts.enabledName", { name: enabledPrompt[1].name })
              : t("prompts.noneEnabled")}
          </div>
        </div>

        {promptEntries.length > 0 && (
          <ListToolbar
            query={list.query}
            onQueryChange={list.setQuery}
            placeholder={t("list.searchPromptsPlaceholder")}
            searchLabel={t("list.searchPrompts")}
            selection={list.selection}
            bulkActions={
              <>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-7 text-xs"
                  disabled={list.isBulkBusy || selectedEnabled.length === 0}
                  onClick={() => void handleBulkDisable()}
                >
                  {t("list.disableSelected")}
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-7 text-xs text-destructive"
                  disabled={list.isBulkBusy}
                  onClick={handleBulkDelete}
                >
                  {t("list.deleteSelected")}
                </Button>
              </>
            }
          />
        )}

        <div className="flex-1 overflow-y-auto pb-16">
          {hasBlockingError(promptsQuery) ? (
            <QueryError
              error={promptsQuery.error}
              onRetry={promptsQuery.refetch}
            />
          ) : loading ? (
            <div className="text-center py-12 text-muted-foreground">
              {t("prompts.loading")}
            </div>
          ) : promptEntries.length === 0 ? (
            <div className="text-center py-12">
              <div className="w-16 h-16 mx-auto mb-4 bg-muted rounded-full flex items-center justify-center">
                <FileText size={24} className="text-muted-foreground" />
              </div>
              <h3 className="text-lg font-medium text-foreground mb-2">
                {t("prompts.empty")}
              </h3>
              <p className="text-muted-foreground text-sm">
                {t("prompts.emptyDescription")}
              </p>
            </div>
          ) : list.visible.length === 0 ? (
            <div className="text-center py-12 text-sm text-muted-foreground">
              {t("list.noMatches")}
            </div>
          ) : (
            <div className="space-y-3">
              {list.visible.map(([id, prompt]) => (
                <div key={id} className="flex items-center gap-3">
                  <Checkbox
                    aria-label={t("list.selectItem", { name: prompt.name })}
                    checked={list.selection.isSelected(id)}
                    onCheckedChange={() => list.selection.toggle(id)}
                  />
                  <div className="flex-1 min-w-0">
                    <PromptListItem
                      id={id}
                      prompt={prompt}
                      onToggle={toggleEnabled}
                      onEdit={handleEdit}
                      onDelete={handleDelete}
                    />
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        {isFormOpen && (
          <PromptFormPanel
            appId={appId}
            editingId={editingId || undefined}
            initialData={editingId ? prompts[editingId] : undefined}
            onSave={savePrompt}
            onClose={() => setIsFormOpen(false)}
          />
        )}

        {confirmDialog && (
          <ConfirmDialog
            isOpen={confirmDialog.isOpen}
            title={t(confirmDialog.titleKey)}
            message={t(confirmDialog.messageKey, confirmDialog.messageParams)}
            onConfirm={confirmDialog.onConfirm}
            onCancel={() => setConfirmDialog(null)}
          />
        )}
      </div>
    );
  },
);

PromptPanel.displayName = "PromptPanel";

export default PromptPanel;
