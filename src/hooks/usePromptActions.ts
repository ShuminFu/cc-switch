import { useState, useCallback } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { promptsApi, type Prompt, type AppId } from "@/lib/api";
import type { PromptSettings } from "@/lib/api/prompts";
import { undoDeleteAction, UNDO_TOAST_DURATION } from "@/lib/trashUndo";

export function usePromptActions(appId: AppId) {
  const { t } = useTranslation();
  const [prompts, setPrompts] = useState<Record<string, Prompt>>({});
  const [loading, setLoading] = useState(false);
  const [settings, setSettings] = useState<PromptSettings | null>(null);
  const [currentFileContent, setCurrentFileContent] = useState<string | null>(
    null,
  );

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      const data = await promptsApi.getPrompts(appId);
      setPrompts(data);
      try {
        setSettings(await promptsApi.getSettings(appId));
      } catch {
        setSettings(null);
      }

      // 同时加载当前文件内容
      try {
        const content = await promptsApi.getCurrentFileContent(appId);
        setCurrentFileContent(content);
      } catch (error) {
        setCurrentFileContent(null);
      }
    } catch (error) {
      toast.error(t("prompts.loadFailed"));
    } finally {
      setLoading(false);
    }
  }, [appId, t]);

  const savePrompt = useCallback(
    async (id: string, prompt: Prompt) => {
      try {
        // AG-14: a prompt shared from another app is saved under its owner.
        const owner = (prompt.ownerApp as AppId | undefined) ?? appId;
        await promptsApi.upsertPrompt(owner, id, {
          ...prompt,
          ownerApp: undefined,
        });
        await reload();
        toast.success(t("prompts.saveSuccess"), { closeButton: true });
      } catch (error) {
        toast.error(t("prompts.saveFailed"), { error });
        throw error;
      }
    },
    [appId, reload, t],
  );

  const deletePrompt = useCallback(
    async (id: string) => {
      try {
        await promptsApi.deletePrompt(appId, id);
        await reload();
        toast.success(t("prompts.deleteSuccess"), {
          closeButton: true,
          action: undoDeleteAction(t, "prompt", id, {
            app: appId,
            onRestored: reload,
          }),
          duration: UNDO_TOAST_DURATION,
        });
      } catch (error) {
        toast.error(t("prompts.deleteFailed"));
        throw error;
      }
    },
    [appId, reload, t],
  );

  const enablePrompt = useCallback(
    async (id: string) => {
      try {
        await promptsApi.enablePrompt(appId, id);
        await reload();
        toast.success(t("prompts.enableSuccess"), { closeButton: true });
      } catch (error) {
        toast.error(t("prompts.enableFailed"));
        throw error;
      }
    },
    [appId, reload, t],
  );

  const toggleEnabled = useCallback(
    async (id: string, enabled: boolean) => {
      // Optimistic update
      const previousPrompts = prompts;
      const target = prompts[id];
      const owner = (target?.ownerApp as AppId | undefined) ?? appId;

      // AG-13: in composition mode (or for a shared prompt) prompts are
      // switched one by one; the others stay as they are.
      if (settings?.compose || target?.ownerApp) {
        setPrompts((prev) => ({
          ...prev,
          [id]: { ...prev[id], enabled },
        }));
        try {
          await promptsApi.setEnabled(owner, id, enabled);
          toast.success(
            enabled ? t("prompts.enableSuccess") : t("prompts.disableSuccess"),
            { closeButton: true },
          );
          await reload();
        } catch (error) {
          setPrompts(previousPrompts);
          toast.error(
            enabled ? t("prompts.enableFailed") : t("prompts.disableFailed"),
            { error },
          );
          throw error;
        }
        return;
      }

      // 如果要启用当前提示词，先禁用其他所有提示词
      if (enabled) {
        const updatedPrompts = Object.keys(prompts).reduce(
          (acc, key) => {
            acc[key] = {
              ...prompts[key],
              enabled: key === id,
            };
            return acc;
          },
          {} as Record<string, Prompt>,
        );
        setPrompts(updatedPrompts);
      } else {
        setPrompts((prev) => ({
          ...prev,
          [id]: {
            ...prev[id],
            enabled: false,
          },
        }));
      }

      try {
        if (enabled) {
          await promptsApi.enablePrompt(appId, id);
          toast.success(t("prompts.enableSuccess"), { closeButton: true });
        } else {
          // 禁用提示词 - 需要后端支持
          await promptsApi.upsertPrompt(appId, id, {
            ...prompts[id],
            enabled: false,
          });
          toast.success(t("prompts.disableSuccess"), { closeButton: true });
        }
        await reload();
      } catch (error) {
        // Rollback on failure
        setPrompts(previousPrompts);
        toast.error(
          enabled ? t("prompts.enableFailed") : t("prompts.disableFailed"),
        );
        throw error;
      }
    },
    [appId, prompts, reload, settings, t],
  );

  /** AG-13: composition on / off. */
  const setCompose = useCallback(
    async (enabled: boolean) => {
      try {
        await promptsApi.setCompose(appId, enabled);
        await reload();
      } catch (error) {
        toast.error(t("prompts.compose.failed"), { error });
      }
    },
    [appId, reload, t],
  );

  /** AG-13: move a prompt up or down among this app's prompts. */
  const move = useCallback(
    async (id: string, delta: -1 | 1) => {
      const ids = Object.values(prompts)
        .filter((p) => !p.ownerApp)
        .sort(
          (a, b) =>
            (a.sortIndex ?? Number.MAX_SAFE_INTEGER) -
              (b.sortIndex ?? Number.MAX_SAFE_INTEGER) ||
            (a.createdAt ?? 0) - (b.createdAt ?? 0),
        )
        .map((p) => p.id);
      const i = ids.indexOf(id);
      const j = i + delta;
      if (i < 0 || j < 0 || j >= ids.length) return;
      [ids[i], ids[j]] = [ids[j], ids[i]];
      try {
        await promptsApi.reorder(appId, ids);
        await reload();
      } catch (error) {
        toast.error(t("prompts.compose.failed"), { error });
      }
    },
    [appId, prompts, reload, t],
  );

  /** CA-13: global variables. */
  const saveVariables = useCallback(
    async (variables: Record<string, string>) => {
      try {
        await promptsApi.setVariables(variables);
        await reload();
        toast.success(t("prompts.variables.saved"), { closeButton: true });
      } catch (error) {
        toast.error(t("prompts.variables.failed"), { error });
        throw error;
      }
    },
    [reload, t],
  );

  const importFromFile = useCallback(async () => {
    try {
      const id = await promptsApi.importFromFile(appId);
      await reload();
      toast.success(t("prompts.importSuccess"), { closeButton: true });
      return id;
    } catch (error) {
      toast.error(t("prompts.importFailed"));
      throw error;
    }
  }, [appId, reload, t]);

  return {
    prompts,
    loading,
    settings,
    setCompose,
    move,
    saveVariables,
    currentFileContent,
    reload,
    savePrompt,
    deletePrompt,
    enablePrompt,
    toggleEnabled,
    importFromFile,
  };
}
