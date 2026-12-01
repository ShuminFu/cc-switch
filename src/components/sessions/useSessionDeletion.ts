import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useQueryClient } from "@tanstack/react-query";
import { useDeleteSessionMutation } from "@/lib/query";
import { sessionsApi } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import type { SessionMeta } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import { getSessionKey } from "./utils";

/**
 * Confirmed deletion of one or many sessions. A single target goes through
 * the delete mutation; several go through `deleteMany`, removing the
 * successful ones from the cache before the refetch completes.
 */
export function useSessionDeletion(onDeleted: (keys: string[]) => void) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const deleteSessionMutation = useDeleteSessionMutation();
  const [deleteTargets, setDeleteTargets] = useState<SessionMeta[] | null>(
    null,
  );
  const [isBatchDeleting, setIsBatchDeleting] = useState(false);
  const isDeleting = deleteSessionMutation.isPending || isBatchDeleting;

  const deleteBatch = async (targets: SessionMeta[]) => {
    setIsBatchDeleting(true);
    try {
      const results = await sessionsApi.deleteMany(
        targets.map((session) => ({
          providerId: session.providerId,
          sessionId: session.sessionId,
          sourcePath: session.sourcePath!,
        })),
      );

      const succeeded = results.filter((result) => result.success);
      const deletedKeys = succeeded.map(
        (result) =>
          `${result.providerId}:${result.sessionId}:${result.sourcePath ?? ""}`,
      );
      const failedErrors = results
        .filter((result) => !result.success)
        .map((result) => result.error || t("common.unknown"));

      if (deletedKeys.length > 0) {
        const deletedKeySet = new Set(deletedKeys);
        queryClient.setQueryData<SessionMeta[]>(queryKeys.sessions, (current) =>
          (current ?? []).filter(
            (session) => !deletedKeySet.has(getSessionKey(session)),
          ),
        );
      }

      succeeded.forEach((result) => {
        queryClient.removeQueries({
          queryKey: queryKeys.sessionMessages(
            result.providerId,
            result.sourcePath,
          ),
        });
      });

      onDeleted(deletedKeys);

      // Report before the refetch; it only refreshes the rest of the list.
      if (deletedKeys.length > 0) {
        toast.success(
          t("sessionManager.batchDeleteSuccess", {
            count: deletedKeys.length,
          }),
        );
      }

      if (failedErrors.length > 0) {
        toast.error(
          t("sessionManager.batchDeleteFailed", {
            failed: failedErrors.length,
          }),
          {
            description: failedErrors[0],
          },
        );
      }

      await queryClient.invalidateQueries({ queryKey: queryKeys.sessions });
    } catch (error) {
      toast.error(
        extractErrorMessage(error) ||
          t("sessionManager.batchDeleteRequestFailed"),
      );
    } finally {
      setIsBatchDeleting(false);
    }
  };

  const confirmDelete = async () => {
    if (!deleteTargets || deleteTargets.length === 0 || isDeleting) {
      return;
    }

    const targets = deleteTargets.filter((session) => session.sourcePath);
    setDeleteTargets(null);

    if (targets.length === 0) {
      return;
    }

    if (targets.length === 1) {
      const [target] = targets;
      try {
        await deleteSessionMutation.mutateAsync({
          providerId: target.providerId,
          sessionId: target.sessionId,
          sourcePath: target.sourcePath!,
        });
      } catch {
        // Reported by the mutation's onError (CCS-1025).
        return;
      }
      onDeleted([getSessionKey(target)]);
      return;
    }

    await deleteBatch(targets);
  };

  const cancelDelete = () => {
    if (!isDeleting) {
      setDeleteTargets(null);
    }
  };

  return {
    deleteTargets,
    requestDelete: setDeleteTargets,
    confirmDelete,
    cancelDelete,
    isDeleting,
    isBatchDeleting,
  };
}
