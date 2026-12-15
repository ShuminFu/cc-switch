import React, { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ExternalLink } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import MarkdownEditor from "@/components/MarkdownEditor";
import {
  useHermesMemory,
  useHermesMemoryLimits,
  useOpenHermesWebUI,
  useSaveHermesMemory,
  useToggleHermesMemoryEnabled,
} from "@/hooks/useHermes";
import { useDarkMode } from "@/hooks/useDarkMode";
import { useConfirmDiscard } from "@/hooks/useDiscardChangesGuard";
import type { HermesMemoryKind } from "@/types";
import { cn } from "@/lib/utils";

type MemoryDrafts = Partial<Record<HermesMemoryKind, string>>;

interface MemoryTabPaneProps {
  kind: HermesMemoryKind;
  limit: number;
  enabled: boolean;
  /** Content of the file on disk; undefined until the first load finishes. */
  savedContent: string | undefined;
  isLoading: boolean;
  /** Unsaved edits, or undefined when the user has not typed in this tab. */
  draft: string | undefined;
  onDraftChange: (kind: HermesMemoryKind, content: string) => void;
  /** Called after `content` was written to disk. */
  onSaved: (kind: HermesMemoryKind, content: string) => void;
}

const MemoryTabPane: React.FC<MemoryTabPaneProps> = ({
  kind,
  limit,
  enabled,
  savedContent,
  isLoading,
  draft,
  onDraftChange,
  onSaved,
}) => {
  const { t } = useTranslation();
  const darkMode = useDarkMode();
  const saveMutation = useSaveHermesMemory();
  const toggleMutation = useToggleHermesMemoryEnabled();
  const loaded = savedContent !== undefined;
  // Once the user types, the draft owns the content until it is saved:
  // refetches must not clobber unsaved edits.
  const content = draft ?? savedContent ?? "";

  const handleSave = async () => {
    try {
      await saveMutation.mutateAsync({ kind, content });
      onSaved(kind, content);
      toast.success(t("hermes.memory.saveSuccess"));
    } catch {
      // useSaveHermesMemory already surfaces a localized error toast.
    }
  };

  const charCount = content.length;
  const isOver = charCount > limit;

  return (
    <div className="flex flex-col gap-3">
      <div
        className={cn(
          "flex items-center justify-between px-3 py-2 rounded-md border",
          enabled ? "bg-muted/30" : "bg-amber-500/10 border-amber-500/30",
        )}
      >
        <div className="flex items-center gap-2">
          <Switch
            checked={enabled}
            disabled={toggleMutation.isPending}
            onCheckedChange={(next) =>
              toggleMutation.mutate({ kind, enabled: next })
            }
          />
          <span className="text-sm">
            {enabled
              ? t("hermes.memory.enableOn")
              : t("hermes.memory.enableOff")}
          </span>
        </div>
        {!enabled && (
          <span className="text-xs text-amber-700 dark:text-amber-400">
            {t("hermes.memory.disabledHint")}
          </span>
        )}
      </div>

      {isLoading && !loaded ? (
        <div className="flex items-center justify-center h-64 text-muted-foreground">
          {t("prompts.loading")}
        </div>
      ) : (
        <MarkdownEditor
          value={content}
          onChange={(next) => onDraftChange(kind, next)}
          darkMode={darkMode}
          minHeight="calc(100vh - 320px)"
        />
      )}

      <div className="flex items-center justify-between gap-3 text-sm">
        <span
          className={cn(
            "text-muted-foreground",
            isOver && "text-red-600 dark:text-red-400 font-medium",
          )}
        >
          {t("hermes.memory.usage", { current: charCount, limit })}
          {isOver ? ` — ${t("hermes.memory.overLimit")}` : ""}
        </span>
        <div className="flex items-center gap-3">
          <span className="hidden md:inline text-xs text-muted-foreground">
            {t("hermes.memory.runtimeNote")}
          </span>
          <Button
            onClick={handleSave}
            disabled={saveMutation.isPending || !loaded}
          >
            {saveMutation.isPending ? t("common.saving") : t("common.save")}
          </Button>
        </div>
      </div>
    </div>
  );
};

const UnsavedMarker: React.FC = () => {
  const { t } = useTranslation();
  const label = t("hermes.memory.unsavedChanges");
  return (
    <>
      <span
        aria-hidden="true"
        title={label}
        className="ml-1.5 inline-block h-1.5 w-1.5 rounded-full bg-current"
      />
      <span className="sr-only">{label}</span>
    </>
  );
};

const HermesMemoryPanel: React.FC = () => {
  const { t } = useTranslation();
  const [activeTab, setActiveTab] = useState<HermesMemoryKind>("memory");
  const openHermesWebUI = useOpenHermesWebUI();
  const { data: limits } = useHermesMemoryLimits(true);
  const memoryQuery = useHermesMemory("memory", true);
  const userQuery = useHermesMemory("user", true);
  // Drafts live here rather than in the tab panes: Radix unmounts the
  // inactive TabsContent, so pane state was lost on every tab switch.
  const [drafts, setDrafts] = useState<MemoryDrafts>({});

  const handleDraftChange = useCallback(
    (kind: HermesMemoryKind, content: string) => {
      setDrafts((prev) => ({ ...prev, [kind]: content }));
    },
    [],
  );

  // The file now holds the saved text, so drop the draft and let later
  // refetches (e.g. an external Hermes write) reach the editor again. A draft
  // the user kept typing in during the save stays.
  const handleSaved = useCallback((kind: HermesMemoryKind, content: string) => {
    setDrafts((prev) => {
      if (prev[kind] !== content) return prev;
      const next = { ...prev };
      delete next[kind];
      return next;
    });
  }, []);

  const memoryLimit = limits?.memory ?? 2200;
  const userLimit = limits?.user ?? 1375;
  const memoryEnabled = limits?.memoryEnabled ?? true;
  const userEnabled = limits?.userEnabled ?? true;
  const memoryDirty =
    drafts.memory !== undefined && drafts.memory !== memoryQuery.data;
  const userDirty = drafts.user !== undefined && drafts.user !== userQuery.data;
  // Back, Escape and the toolbar ask before dropping unsaved drafts.
  const { confirmDialog } = useConfirmDiscard(memoryDirty || userDirty, {
    guardNavigation: true,
  });

  return (
    <div className="flex flex-col h-full">
      <Tabs
        value={activeTab}
        onValueChange={(v) => setActiveTab(v as HermesMemoryKind)}
        className="flex-1 flex flex-col"
      >
        <div className="px-6 pt-4 flex items-center justify-between gap-3 flex-wrap">
          <TabsList>
            <TabsTrigger value="memory">
              {t("hermes.memory.agentTab")}
              {memoryDirty && <UnsavedMarker />}
            </TabsTrigger>
            <TabsTrigger value="user">
              {t("hermes.memory.userTab")}
              {userDirty && <UnsavedMarker />}
            </TabsTrigger>
          </TabsList>
          <Button
            variant="outline"
            size="sm"
            onClick={() => void openHermesWebUI("/config")}
          >
            <ExternalLink className="w-3.5 h-3.5 mr-1" />
            {t("hermes.memory.openConfig")}
          </Button>
        </div>

        <TabsContent value="memory" className="flex-1 px-6 pb-4 mt-4">
          <MemoryTabPane
            kind="memory"
            limit={memoryLimit}
            enabled={memoryEnabled}
            savedContent={memoryQuery.data}
            isLoading={memoryQuery.isLoading}
            draft={drafts.memory}
            onDraftChange={handleDraftChange}
            onSaved={handleSaved}
          />
        </TabsContent>
        <TabsContent value="user" className="flex-1 px-6 pb-4 mt-4">
          <MemoryTabPane
            kind="user"
            limit={userLimit}
            enabled={userEnabled}
            savedContent={userQuery.data}
            isLoading={userQuery.isLoading}
            draft={drafts.user}
            onDraftChange={handleDraftChange}
            onSaved={handleSaved}
          />
        </TabsContent>
      </Tabs>
      {confirmDialog}
    </div>
  );
};

export default HermesMemoryPanel;
