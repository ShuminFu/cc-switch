import React, { useCallback, useEffect, useState } from "react";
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
import type { HermesMemoryKind } from "@/types";
import { cn } from "@/lib/utils";

type MemoryTextByKind = Partial<Record<HermesMemoryKind, string>>;

const normalizeEol = (text: string) => text.replace(/\r\n?/g, "\n");

/**
 * Whether a memory draft differs from the last loaded/saved content. Line
 * endings are normalised because CodeMirror converts CRLF files to LF.
 */
export function isMemoryDirty(
  draft: string | undefined,
  saved: string | undefined,
): boolean {
  return (
    draft !== undefined && normalizeEol(draft) !== normalizeEol(saved ?? "")
  );
}

interface MemoryTabPaneProps {
  kind: HermesMemoryKind;
  limit: number;
  enabled: boolean;
  /** Unsaved buffer owned by the parent; `undefined` until first hydration. */
  draft: string | undefined;
  dirty: boolean;
  onDraftChange: (kind: HermesMemoryKind, text: string) => void;
  /** Seeds both the draft and the saved snapshot from loaded data. */
  onHydrate: (kind: HermesMemoryKind, text: string) => void;
  onSaved: (kind: HermesMemoryKind, text: string) => void;
}

const MemoryTabPane: React.FC<MemoryTabPaneProps> = ({
  kind,
  limit,
  enabled,
  draft,
  dirty,
  onDraftChange,
  onHydrate,
  onSaved,
}) => {
  const { t } = useTranslation();
  const darkMode = useDarkMode();
  // Only query until the draft is hydrated: the pane remounts on every tab
  // switch, and the parent already holds the content from then on.
  const { data, isLoading } = useHermesMemory(kind, draft === undefined);
  const saveMutation = useSaveHermesMemory();
  const toggleMutation = useToggleHermesMemoryEnabled();
  const loaded = draft !== undefined;
  const content = draft ?? "";

  // Hydrate the parent-owned draft from query data only once. Later refetches
  // (e.g. after a successful save) and tab switches must not clobber in-flight
  // user edits — the user owns the draft until they click Save again.
  useEffect(() => {
    if (draft === undefined && data !== undefined) {
      onHydrate(kind, data);
    }
  }, [draft, data, kind, onHydrate]);

  const handleSave = async () => {
    if (draft === undefined) return;
    const text = draft;
    try {
      await saveMutation.mutateAsync({ kind, content: text });
      onSaved(kind, text);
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
          onChange={(text) => onDraftChange(kind, text)}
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
          {dirty && (
            <span className="text-xs text-muted-foreground">
              {t("hermes.memory.unsaved")}
            </span>
          )}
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

/** Small amber dot plus screen-reader text marking a tab with unsaved edits. */
const UnsavedTabMarker: React.FC = () => {
  const { t } = useTranslation();
  return (
    <>
      <span
        aria-hidden="true"
        className="ml-1.5 inline-block h-1.5 w-1.5 rounded-full bg-amber-500"
      />
      <span className="sr-only">{t("hermes.memory.unsaved")}</span>
    </>
  );
};

const HermesMemoryPanel: React.FC = () => {
  const { t } = useTranslation();
  const [activeTab, setActiveTab] = useState<HermesMemoryKind>("memory");
  const openHermesWebUI = useOpenHermesWebUI();
  const { data: limits } = useHermesMemoryLimits(true);

  // Drafts live here (not in the panes): Radix unmounts the inactive tab, so
  // pane-local state would be lost on every tab switch.
  const [drafts, setDrafts] = useState<MemoryTextByKind>({});
  const [saved, setSaved] = useState<MemoryTextByKind>({});

  const handleDraftChange = useCallback(
    (kind: HermesMemoryKind, text: string) => {
      setDrafts((prev) => ({ ...prev, [kind]: text }));
    },
    [],
  );
  const handleHydrate = useCallback((kind: HermesMemoryKind, text: string) => {
    setDrafts((prev) =>
      prev[kind] === undefined ? { ...prev, [kind]: text } : prev,
    );
    setSaved((prev) => ({ ...prev, [kind]: text }));
  }, []);
  const handleSaved = useCallback((kind: HermesMemoryKind, text: string) => {
    setSaved((prev) => ({ ...prev, [kind]: text }));
  }, []);

  const memoryDirty = isMemoryDirty(drafts.memory, saved.memory);
  const userDirty = isMemoryDirty(drafts.user, saved.user);

  const memoryLimit = limits?.memory ?? 2200;
  const userLimit = limits?.user ?? 1375;
  const memoryEnabled = limits?.memoryEnabled ?? true;
  const userEnabled = limits?.userEnabled ?? true;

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
              {memoryDirty && <UnsavedTabMarker />}
            </TabsTrigger>
            <TabsTrigger value="user">
              {t("hermes.memory.userTab")}
              {userDirty && <UnsavedTabMarker />}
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
            draft={drafts.memory}
            dirty={memoryDirty}
            onDraftChange={handleDraftChange}
            onHydrate={handleHydrate}
            onSaved={handleSaved}
          />
        </TabsContent>
        <TabsContent value="user" className="flex-1 px-6 pb-4 mt-4">
          <MemoryTabPane
            kind="user"
            limit={userLimit}
            enabled={userEnabled}
            draft={drafts.user}
            dirty={userDirty}
            onDraftChange={handleDraftChange}
            onHydrate={handleHydrate}
            onSaved={handleSaved}
          />
        </TabsContent>
      </Tabs>
    </div>
  );
};

export default HermesMemoryPanel;
