import { useState, useCallback, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { toast } from "sonner";
import { promptsApi, type Prompt, type AppId } from "@/lib/api";
import { extractErrorMessage, translateCommandError } from "@/utils/errorUtils";

/**
 * Why a prompt action failed, e.g. a live CLAUDE.md that is not UTF-8 and was
 * left untouched (CCS-228); translated when the backend sent an i18n key.
 */
const failureToast = (error: unknown, t: TFunction) => {
  const description =
    translateCommandError(error, t) || extractErrorMessage(error);
  return description ? { description } : undefined;
};

export function usePromptActions(appId: AppId) {
  const { t } = useTranslation();
  const [prompts, setPrompts] = useState<Record<string, Prompt>>({});
  const [loading, setLoading] = useState(false);
  // True while an enable/disable request (and its reload) runs.
  const [toggling, setToggling] = useState(false);
  const togglingRef = useRef(false);
  // Only the latest reload may update the list, so an older response that
  // arrives late cannot overwrite newer data.
  const reloadIdRef = useRef(0);

  const reload = useCallback(async () => {
    const requestId = ++reloadIdRef.current;
    setLoading(true);
    try {
      const data = await promptsApi.getPrompts(appId);
      if (requestId === reloadIdRef.current) setPrompts(data);
    } catch (error) {
      if (requestId === reloadIdRef.current) {
        toast.error(t("prompts.loadFailed"));
      }
    } finally {
      if (requestId === reloadIdRef.current) setLoading(false);
    }
  }, [appId, t]);

  const savePrompt = useCallback(
    async (id: string, prompt: Prompt) => {
      try {
        await promptsApi.upsertPrompt(appId, id, prompt);
        await reload();
        toast.success(t("prompts.saveSuccess"), { closeButton: true });
      } catch (error) {
        toast.error(t("prompts.saveFailed"), failureToast(error, t));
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
        toast.success(t("prompts.deleteSuccess"), { closeButton: true });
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
        toast.error(t("prompts.enableFailed"), failureToast(error, t));
        throw error;
      }
    },
    [appId, reload, t],
  );

  const toggleEnabled = useCallback(
    async (id: string, enabled: boolean) => {
      // One toggle at a time: enabling a prompt disables all others, so a
      // second request would be built from a stale optimistic snapshot.
      if (togglingRef.current) return;
      togglingRef.current = true;
      setToggling(true);

      // Optimistic update
      const previousPrompts = prompts;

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
        // Rollback on failure. The toast reports the error, so it is not
        // rethrown into the toggle's click handler.
        setPrompts(previousPrompts);
        toast.error(
          enabled ? t("prompts.enableFailed") : t("prompts.disableFailed"),
          failureToast(error, t),
        );
      } finally {
        togglingRef.current = false;
        setToggling(false);
      }
    },
    [appId, prompts, reload, t],
  );

  const importFromFile = useCallback(async () => {
    try {
      const id = await promptsApi.importFromFile(appId);
      await reload();
      toast.success(t("prompts.importSuccess"), { closeButton: true });
      return id;
    } catch (error) {
      toast.error(t("prompts.importFailed"), failureToast(error, t));
      throw error;
    }
  }, [appId, reload, t]);

  return {
    prompts,
    loading,
    toggling,
    reload,
    savePrompt,
    deletePrompt,
    enablePrompt,
    toggleEnabled,
    importFromFile,
  };
}
