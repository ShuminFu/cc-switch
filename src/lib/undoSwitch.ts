/**
 * Quick undo of a switch (CCS-1305): the success toast, the command palette
 * and the mini switcher go back to the state before the latest switch
 * through the existing history revert (CCS-1015), a whole operation at once
 * when the entry belongs to a group (CCS-1304).
 */
import type { QueryClient } from "@tanstack/react-query";
import { providersApi, type AppId } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import type { SwitchRevertResult } from "@/lib/api/providers";

/** How long the success toast offers "Undo". */
export const UNDO_TOAST_MS = 8000;

/**
 * Reverts history entry `entryId`, or the latest entry (of `app`, or of
 * any app) when no id is given. Returns `null` when there is nothing to
 * undo. Invalidates the provider lists and the history afterwards.
 */
export async function undoSwitch(
  queryClient: QueryClient,
  options: { entryId?: string; app?: AppId } = {},
): Promise<SwitchRevertResult | null> {
  let result: SwitchRevertResult;
  if (options.entryId) {
    result = await providersApi.revertSwitchHistory(options.entryId, "before");
  } else {
    const [latest] = await providersApi.listSwitchHistory(options.app);
    if (!latest) return null;
    result = latest.groupId
      ? await providersApi.revertSwitchHistoryGroup(latest.groupId, "before")
      : await providersApi.revertSwitchHistory(latest.id, "before");
  }
  await Promise.all([
    queryClient.invalidateQueries({ queryKey: queryKeys.providers.all }),
    queryClient.invalidateQueries({ queryKey: queryKeys.switchHistory.all }),
  ]);
  return result;
}
