import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useQueryClient } from "@tanstack/react-query";
import { useDeleteSessionMutation, useSessionsQuery } from "@/lib/query";
import { sessionsApi } from "@/lib/api";
import type { SessionMeta } from "@/types";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { TooltipProvider } from "@/components/ui/tooltip";
import { extractErrorMessage } from "@/utils/errorUtils";
import { queryKeys } from "@/lib/query/keys";
import { SessionList } from "./SessionList";
import { SessionDetail } from "./SessionDetail";
import { useSessionListState } from "./useSessionListState";
import { useSessionSelection } from "./useSessionSelection";
import { formatSessionTitle, getSessionKey } from "./utils";
import { hasBlockingError } from "@/components/common/QueryState";

export function SessionManagerPage({ appId }: { appId: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const sessionsQuery = useSessionsQuery();
  const { data, isLoading, refetch } = sessionsQuery;
  const sessions = useMemo(() => data ?? [], [data]);
  const [deleteTargets, setDeleteTargets] = useState<SessionMeta[] | null>(
    null,
  );
  const [isBatchDeleting, setIsBatchDeleting] = useState(false);

  const list = useSessionListState({ appId, sessions, isLoading });
  const selection = useSessionSelection({
    sessions,
    filteredSessions: list.filteredSessions,
  });

  const deleteSessionMutation = useDeleteSessionMutation();
  const isDeleting = deleteSessionMutation.isPending || isBatchDeleting;

  const handleCopy = useCallback(
    async (text: string, successMessage: string) => {
      try {
        await navigator.clipboard.writeText(text);
        toast.success(successMessage);
      } catch (error) {
        toast.error(extractErrorMessage(error) || t("common.error"));
      }
    },
    [t],
  );

  const handleDeleteConfirm = async () => {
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
      await deleteSessionMutation.mutateAsync({
        providerId: target.providerId,
        sessionId: target.sessionId,
        sourcePath: target.sourcePath!,
      });
      selection.deselectKeys([getSessionKey(target)]);
      return;
    }

    setIsBatchDeleting(true);
    try {
      const results = await sessionsApi.deleteMany(
        targets.map((session) => ({
          providerId: session.providerId,
          sessionId: session.sessionId,
          sourcePath: session.sourcePath!,
        })),
      );

      const deletedKeys = results
        .filter((result) => result.success)
        .map(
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

      results
        .filter((result) => result.success)
        .forEach((result) => {
          queryClient.removeQueries({
            queryKey: queryKeys.sessionMessages(
              result.providerId,
              result.sourcePath,
            ),
          });
        });

      selection.deselectKeys(deletedKeys);

      await queryClient.invalidateQueries({ queryKey: queryKeys.sessions });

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
    } catch (error) {
      toast.error(
        extractErrorMessage(error) ||
          t("sessionManager.batchDeleteRequestFailed"),
      );
    } finally {
      setIsBatchDeleting(false);
    }
  };

  const openBatchDeleteDialog = () => {
    if (selection.selectedDeletableSessions.length === 0) return;
    setDeleteTargets(selection.selectedDeletableSessions);
  };

  return (
    <TooltipProvider>
      <div
        className="mx-auto px-4 sm:px-6 flex flex-col h-full min-h-0"
        onWheel={(e) => e.stopPropagation()}
      >
        <div className="flex-1 overflow-hidden flex flex-col gap-4">
          {/* 主内容区域 - 左右分栏 */}
          <div className="flex-1 overflow-hidden grid gap-4 md:grid-cols-[320px_1fr]">
            {/* 左侧会话列表 */}
            <SessionList
              list={list}
              selection={selection}
              isLoading={isLoading}
              loadError={
                hasBlockingError(sessionsQuery)
                  ? sessionsQuery.error
                  : undefined
              }
              isDeleting={isDeleting}
              isBatchDeleting={isBatchDeleting}
              onRefresh={() => void refetch()}
              onBatchDelete={openBatchDeleteDialog}
            />

            {/* 右侧会话详情 */}
            <SessionDetail
              session={list.selectedSession}
              selectedKey={list.selectedKey}
              searchQuery={list.search}
              isDeleting={isDeleting}
              onDelete={(session) => setDeleteTargets([session])}
              onCopy={handleCopy}
            />
          </div>
        </div>
      </div>
      <ConfirmDialog
        isOpen={Boolean(deleteTargets)}
        title={
          deleteTargets && deleteTargets.length > 1
            ? t("sessionManager.batchDeleteConfirmTitle")
            : t("sessionManager.deleteConfirmTitle")
        }
        message={
          deleteTargets && deleteTargets.length > 1
            ? t("sessionManager.batchDeleteConfirmMessage", {
                count: deleteTargets.length,
              })
            : deleteTargets?.[0]
              ? t("sessionManager.deleteConfirmMessage", {
                  title: formatSessionTitle(deleteTargets[0]),
                  sessionId: deleteTargets[0].sessionId,
                })
              : ""
        }
        confirmText={
          deleteTargets && deleteTargets.length > 1
            ? t("sessionManager.batchDeleteConfirmAction")
            : t("sessionManager.deleteConfirmAction")
        }
        cancelText={t("common.cancel")}
        variant="destructive"
        onConfirm={() => void handleDeleteConfirm()}
        onCancel={() => {
          if (!isDeleting) {
            setDeleteTargets(null);
          }
        }}
      />
    </TooltipProvider>
  );
}
