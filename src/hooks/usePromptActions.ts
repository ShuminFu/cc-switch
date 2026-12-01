import { useCallback } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { promptsApi, type Prompt, type AppId } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";

/**
 * REF-27: prompts live in react-query (`queryKeys.prompts.byApp`) like every
 * other resource, so deep-link imports and profile switches refresh them by
 * invalidating the key instead of a window CustomEvent.
 */
export function usePromptActions(appId: AppId, enabled = true) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const query = useQuery({
    queryKey: queryKeys.prompts.byApp(appId),
    queryFn: () => promptsApi.getPrompts(appId),
    enabled,
  });
  const prompts = query.data ?? {};

  const reload = useCallback(
    () =>
      queryClient.invalidateQueries({
        queryKey: queryKeys.prompts.byApp(appId),
      }),
    [queryClient, appId],
  );

  const run = useCallback(
    async <T>(
      action: () => Promise<T>,
      successKey: string,
      failureKey: string,
    ): Promise<T> => {
      try {
        const result = await action();
        await reload();
        toast.success(t(successKey), { closeButton: true });
        return result;
      } catch (error) {
        toast.error(t(failureKey));
        throw error;
      }
    },
    [reload, t],
  );

  const savePrompt = useCallback(
    (id: string, prompt: Prompt) =>
      run(
        () => promptsApi.upsertPrompt(appId, id, prompt),
        "prompts.saveSuccess",
        "prompts.saveFailed",
      ),
    [appId, run],
  );

  const deletePrompt = useCallback(
    (id: string) =>
      run(
        () => promptsApi.deletePrompt(appId, id),
        "prompts.deleteSuccess",
        "prompts.deleteFailed",
      ),
    [appId, run],
  );

  /** UX-07 bulk delete: no per-item toast; one reload at the end. */
  const deletePromptQuiet = useCallback(
    (id: string) => promptsApi.deletePrompt(appId, id),
    [appId],
  );

  const enablePrompt = useCallback(
    (id: string) =>
      run(
        () => promptsApi.enablePrompt(appId, id),
        "prompts.enableSuccess",
        "prompts.enableFailed",
      ),
    [appId, run],
  );

  const toggleEnabled = useCallback(
    async (id: string, enabled: boolean) => {
      const key = queryKeys.prompts.byApp(appId);
      await queryClient.cancelQueries({ queryKey: key });
      const previous =
        queryClient.getQueryData<Record<string, Prompt>>(key) ?? {};
      // Optimistic update: enabling one prompt disables all others
      queryClient.setQueryData<Record<string, Prompt>>(key, (old = {}) =>
        Object.fromEntries(
          Object.entries(old).map(([k, p]) => [
            k,
            enabled
              ? { ...p, enabled: k === id }
              : k === id
                ? { ...p, enabled: false }
                : p,
          ]),
        ),
      );
      try {
        if (enabled) {
          await promptsApi.enablePrompt(appId, id);
          toast.success(t("prompts.enableSuccess"), { closeButton: true });
        } else {
          await promptsApi.upsertPrompt(appId, id, {
            ...previous[id],
            enabled: false,
          });
          toast.success(t("prompts.disableSuccess"), { closeButton: true });
        }
        await reload();
      } catch (error) {
        queryClient.setQueryData(key, previous);
        toast.error(
          enabled ? t("prompts.enableFailed") : t("prompts.disableFailed"),
        );
        throw error;
      }
    },
    [appId, queryClient, reload, t],
  );

  const importFromFile = useCallback(
    () =>
      run(
        () => promptsApi.importFromFile(appId),
        "prompts.importSuccess",
        "prompts.importFailed",
      ),
    [appId, run],
  );

  return {
    prompts,
    loading: query.isLoading,
    /** UX-01: set when the list failed to load (render it, not "empty"). */
    query,
    reload,
    savePrompt,
    deletePrompt,
    deletePromptQuiet,
    enablePrompt,
    toggleEnabled,
    importFromFile,
  };
}
