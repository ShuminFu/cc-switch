import React, { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { FileText, Variable } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Label } from "@/components/ui/label";
import { type AppId } from "@/lib/api";
import { usePromptActions } from "@/hooks/usePromptActions";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import PromptListItem from "./PromptListItem";
import PromptFormPanel from "./PromptFormPanel";
import { PromptHistoryDialog } from "./PromptHistoryDialog";
import { ConfirmDialog } from "../ConfirmDialog";
import { PromptVariablesDialog } from "./PromptVariablesDialog";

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
    const [historyId, setHistoryId] = useState<string | null>(null);
    const [variablesOpen, setVariablesOpen] = useState(false);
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
      reload,
      savePrompt,
      deletePrompt,
      toggleEnabled,
      settings,
      setCompose,
      move,
      saveVariables,
    } = usePromptActions(appId);
    const compose = settings?.compose === true;

    useEffect(() => {
      if (open) reload();
    }, [open, reload]);

    // Listen for prompt import events from deep link
    useEffect(() => {
      const handlePromptImported = (event: Event) => {
        const customEvent = event as CustomEvent;
        // Reload if the import is for this app
        if (customEvent.detail?.app === appId) {
          reload();
        }
      };

      window.addEventListener("prompt-imported", handlePromptImported);
      return () => {
        window.removeEventListener("prompt-imported", handlePromptImported);
      };
    }, [appId, reload]);

    // 应用项目 Profile 会切换激活的 prompt（prompts 非 react-query，需主动 reload）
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

    // AG-13: listed in composition order (own prompts, then shared ones).
    const promptEntries = useMemo(
      () =>
        Object.entries(prompts).sort(
          ([, a], [, b]) =>
            Number(Boolean(a.ownerApp)) - Number(Boolean(b.ownerApp)) ||
            (a.sortIndex ?? Number.MAX_SAFE_INTEGER) -
              (b.sortIndex ?? Number.MAX_SAFE_INTEGER) ||
            (a.createdAt ?? 0) - (b.createdAt ?? 0),
        ),
      [prompts],
    );
    const ownIds = promptEntries
      .filter(([, p]) => !p.ownerApp)
      .map(([id]) => id);

    const enabledPrompts = promptEntries.filter(([_, p]) => p.enabled);
    const enabledPrompt = enabledPrompts[0];

    return (
      <div className="flex flex-col flex-1 min-h-0 px-6">
        <div className="flex-shrink-0 py-4 glass rounded-xl border border-white/10 mb-4 px-6">
          <div className="text-sm text-muted-foreground">
            {t("prompts.count", { count: promptEntries.length })} ·{" "}
            {compose && enabledPrompts.length > 0
              ? t("prompts.compose.enabledCount", {
                  count: enabledPrompts.length,
                })
              : enabledPrompt
                ? t("prompts.enabledName", { name: enabledPrompt[1].name })
                : t("prompts.noneEnabled")}
          </div>
          <div className="mt-3 flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              <Switch
                id="prompt-compose"
                checked={compose}
                onCheckedChange={(v) => void setCompose(v)}
              />
              <Label htmlFor="prompt-compose" className="text-sm">
                {t("prompts.compose.label")}
              </Label>
              <span className="text-xs text-muted-foreground">
                {t("prompts.compose.hint")}
              </span>
            </div>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="gap-1.5"
              onClick={() => setVariablesOpen(true)}
            >
              <Variable size={14} />
              {t("prompts.variables.open")}
            </Button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto pb-16">
          {loading ? (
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
          ) : (
            <div className="space-y-3">
              {promptEntries.map(([id, prompt]) => (
                <PromptListItem
                  key={id}
                  id={id}
                  prompt={prompt}
                  onMoveUp={
                    compose && !prompt.ownerApp && ownIds.indexOf(id) > 0
                      ? () => void move(id, -1)
                      : undefined
                  }
                  onMoveDown={
                    compose &&
                    !prompt.ownerApp &&
                    ownIds.indexOf(id) < ownIds.length - 1
                      ? () => void move(id, 1)
                      : undefined
                  }
                  onToggle={toggleEnabled}
                  onEdit={handleEdit}
                  onHistory={setHistoryId}
                  onDelete={handleDelete}
                />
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

        {historyId && prompts[historyId] && (
          <PromptHistoryDialog
            appId={appId}
            prompt={prompts[historyId]}
            onClose={() => setHistoryId(null)}
            onRestored={reload}
          />
        )}

        <PromptVariablesDialog
          open={variablesOpen}
          settings={settings}
          onSave={saveVariables}
          onClose={() => setVariablesOpen(false)}
        />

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
