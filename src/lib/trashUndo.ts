import type { TFunction } from "i18next";
import { trashApi, type TrashKind } from "@/lib/api/trash";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

/** How long a delete toast offers "Undo". */
export const UNDO_TOAST_DURATION = 10_000;

/**
 * UX-15: a toast action that restores a deleted item from the trash.
 * `onRestored` refreshes whatever the caller shows.
 */
export function undoDeleteAction(
  t: TFunction,
  kind: TrashKind,
  itemId: string,
  options: { app?: string | null; onRestored?: () => unknown } = {},
) {
  return {
    label: t("common.undo"),
    onClick: async () => {
      try {
        const restored = await trashApi.restoreLatest(
          kind,
          itemId,
          options.app,
        );
        if (!restored) {
          toast.error(t("trash.undoUnavailable"));
          return;
        }
        await options.onRestored?.();
        toast.success(t("trash.undoRestored"));
      } catch (error) {
        toast.error(
          t("trash.undoFailed", { error: extractErrorMessage(error) }),
          { error },
        );
      }
    },
  };
}
