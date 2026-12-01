import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useDeleteSessionMutation, useSessionsQuery } from "@/lib/query";
import { sessionsApi } from "@/lib/api";
import type { SessionMeta } from "@/types";
import { Card, CardHeader, CardContent } from "@/components/ui/card";
import { ScrollArea } from "@/components/ui/scroll-area";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { TooltipProvider } from "@/components/ui/tooltip";
import { extractErrorMessage } from "@/utils/errorUtils";
import { useSessionFilters } from "@/hooks/useSessionFilters";
import { requestSettingsFocus } from "@/lib/settingsNavigation";
import { SessionListToolbar } from "./SessionListToolbar";
import { SessionList } from "./SessionList";
import { SessionDetail } from "./SessionDetail";
import { SessionCleanupDialog } from "./SessionCleanupDialog";
import { annotationFor } from "./annotations";
import { useSessionAnnotations } from "@/hooks/useSessionAnnotations";
import { formatSessionTitle, getSessionKey } from "./utils";

export function SessionManagerPage({ appId }: { appId: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data, isLoading, refetch } = useSessionsQuery();
  // UX-13: cost per session from linked usage rows.
  const { data: costList } = useQuery({
    queryKey: ["sessions", "costs"],
    queryFn: sessionsApi.costs,
    staleTime: 60_000,
  });
  const sessionCosts = useMemo(
    () =>
      new Map(
        (costList ?? []).map((c) => [
          `${c.providerId}:${c.sessionId}:${c.sourcePath ?? ""}`,
          c,
        ]),
      ),
    [costList],
  );
  const sessions = useMemo(() => data ?? [], [data]);
  const [deleteTargets, setDeleteTargets] = useState<SessionMeta[] | null>(
    null,
  );
  const [selectedSessionKeys, setSelectedSessionKeys] = useState<Set<string>>(
    () => new Set(),
  );
  const [isBatchDeleting, setIsBatchDeleting] = useState(false);
  const [selectionMode, setSelectionMode] = useState(false);
  const [cleanupOpen, setCleanupOpen] = useState(false);
  // AG-11: pins sort first; `#tag` filters by tag.
  const { annotations, save: saveAnnotation } = useSessionAnnotations();

  const {
    search,
    setSearch,
    providerFilter,
    setProviderFilter,
    listViewMode,
    setListViewMode,
    listViewModeLabel,
    filteredSessions,
    contentHits,
    contentSearchStatus,
    groupedSessions,
    expandedProviderGroups,
    expandedDirectoryGroups,
    toggleProviderGroup,
    toggleDirectoryGroup,
    handleCollapseAllGroups,
  } = useSessionFilters({ sessions, appId, isLoading, annotations });
  const [selectedKey, setSelectedKey] = useState<string | null>(null);

  useEffect(() => {
    if (filteredSessions.length === 0) {
      setSelectedKey(null);
      return;
    }
    const exists = selectedKey
      ? filteredSessions.some(
          (session) => getSessionKey(session) === selectedKey,
        )
      : false;
    if (!exists) {
      setSelectedKey(getSessionKey(filteredSessions[0]));
    }
  }, [filteredSessions, selectedKey]);

  const selectedSession = useMemo(() => {
    if (!selectedKey) return null;
    return (
      filteredSessions.find(
        (session) => getSessionKey(session) === selectedKey,
      ) || null
    );
  }, [filteredSessions, selectedKey]);

  const deleteSessionMutation = useDeleteSessionMutation();
  const isDeleting = deleteSessionMutation.isPending || isBatchDeleting;

  useEffect(() => {
    const validKeys = new Set(
      sessions.map((session) => getSessionKey(session)),
    );
    setSelectedSessionKeys((current) => {
      let changed = false;
      const next = new Set<string>();
      current.forEach((key) => {
        if (validKeys.has(key)) {
          next.add(key);
        } else {
          changed = true;
        }
      });
      return changed ? next : current;
    });
  }, [sessions]);

  const handleCopy = useCallback(
    async (text: string, successMessage: string) => {
      try {
        await navigator.clipboard.writeText(text);
        toast.success(successMessage);
      } catch (error) {
        toast.error(
          extractErrorMessage(error) ||
            t("common.error", { defaultValue: "Copy failed" }),
        );
      }
    },
    [t],
  );

  const handleResume = async () => {
    if (!selectedSession?.resumeCommand) return;

    try {
      await sessionsApi.launchTerminal({
        command: selectedSession.resumeCommand,
        cwd: selectedSession.projectDir ?? undefined,
      });
      toast.success(t("sessionManager.terminalLaunched"));
    } catch (error) {
      const fallback = selectedSession.resumeCommand;
      await handleCopy(fallback, t("sessionManager.resumeFallbackCopied"));
      toast.error(extractErrorMessage(error) || t("sessionManager.openFailed"));
    }
  };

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
      setSelectedSessionKeys((current) => {
        const next = new Set(current);
        next.delete(getSessionKey(target));
        return next;
      });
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
        queryClient.setQueryData<SessionMeta[]>(["sessions"], (current) =>
          (current ?? []).filter(
            (session) => !deletedKeySet.has(getSessionKey(session)),
          ),
        );
      }

      results
        .filter((result) => result.success)
        .forEach((result) => {
          queryClient.removeQueries({
            queryKey: ["sessionMessages", result.providerId, result.sourcePath],
          });
        });

      setSelectedSessionKeys((current) => {
        const next = new Set(current);
        deletedKeys.forEach((key) => next.delete(key));
        return next;
      });

      await queryClient.invalidateQueries({ queryKey: ["sessions"] });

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

  const deletableFilteredSessions = useMemo(
    () => filteredSessions.filter((session) => Boolean(session.sourcePath)),
    [filteredSessions],
  );

  const selectedSessions = useMemo(
    () =>
      sessions.filter((session) =>
        selectedSessionKeys.has(getSessionKey(session)),
      ),
    [sessions, selectedSessionKeys],
  );

  const selectedDeletableSessions = useMemo(
    () => selectedSessions.filter((session) => Boolean(session.sourcePath)),
    [selectedSessions],
  );

  useEffect(() => {
    if (!selectionMode) return;

    const visibleKeys = new Set(
      deletableFilteredSessions.map((session) => getSessionKey(session)),
    );

    setSelectedSessionKeys((current) => {
      let changed = false;
      const next = new Set<string>();

      current.forEach((key) => {
        if (visibleKeys.has(key)) {
          next.add(key);
        } else {
          changed = true;
        }
      });

      return changed ? next : current;
    });
  }, [deletableFilteredSessions, selectionMode]);

  const allFilteredSelected =
    deletableFilteredSessions.length > 0 &&
    deletableFilteredSessions.every((session) =>
      selectedSessionKeys.has(getSessionKey(session)),
    );

  const toggleSessionChecked = (session: SessionMeta, checked: boolean) => {
    if (!session.sourcePath) return;
    const key = getSessionKey(session);
    setSelectedSessionKeys((current) => {
      const next = new Set(current);
      if (checked) {
        next.add(key);
      } else {
        next.delete(key);
      }
      return next;
    });
  };

  const toggleSessionGroupChecked = (
    groupSessions: SessionMeta[],
    checked: boolean,
  ) => {
    const selectableSessions = groupSessions.filter((session) =>
      Boolean(session.sourcePath),
    );
    if (selectableSessions.length === 0) return;

    setSelectedSessionKeys((current) => {
      const next = new Set(current);
      selectableSessions.forEach((session) => {
        const sessionKey = getSessionKey(session);
        if (checked) {
          next.add(sessionKey);
        } else {
          next.delete(sessionKey);
        }
      });
      return next;
    });
  };

  const handleToggleSelectAll = () => {
    setSelectedSessionKeys((current) => {
      const next = new Set(current);
      if (allFilteredSelected) {
        deletableFilteredSessions.forEach((session) =>
          next.delete(getSessionKey(session)),
        );
      } else {
        deletableFilteredSessions.forEach((session) =>
          next.add(getSessionKey(session)),
        );
      }
      return next;
    });
  };

  const openBatchDeleteDialog = () => {
    if (selectedDeletableSessions.length === 0) return;
    setDeleteTargets(selectedDeletableSessions);
  };

  const exitSelectionMode = () => {
    setSelectionMode(false);
    setSelectedSessionKeys(new Set());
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
            <Card className="flex flex-col flex-1 min-h-0 overflow-hidden">
              <CardHeader className="py-2 px-3 border-b">
                <SessionListToolbar
                  search={search}
                  setSearch={setSearch}
                  providerFilter={providerFilter}
                  setProviderFilter={setProviderFilter}
                  listViewMode={listViewMode}
                  setListViewMode={setListViewMode}
                  listViewModeLabel={listViewModeLabel}
                  filteredCount={filteredSessions.length}
                  deletableFilteredCount={deletableFilteredSessions.length}
                  selectedDeletableCount={selectedDeletableSessions.length}
                  allFilteredSelected={allFilteredSelected}
                  selectionMode={selectionMode}
                  isDeleting={isDeleting}
                  isBatchDeleting={isBatchDeleting}
                  onEnterSelectionMode={() => setSelectionMode(true)}
                  onExitSelectionMode={exitSelectionMode}
                  onToggleSelectAll={handleToggleSelectAll}
                  onClearSelection={() => setSelectedSessionKeys(new Set())}
                  onBatchDelete={openBatchDeleteDialog}
                  onCollapseAllGroups={handleCollapseAllGroups}
                  onRefresh={() => void refetch()}
                  onCleanup={() => setCleanupOpen(true)}
                />
              </CardHeader>
              {search.trim() && contentSearchStatus?.enabled === false && (
                <div className="border-b px-3 py-1.5 text-[11px] text-muted-foreground">
                  {t("sessionManager.contentSearchOff")}{" "}
                  <button
                    type="button"
                    className="text-primary underline-offset-2 hover:underline"
                    onClick={() => requestSettingsFocus("sessionSearchIndex")}
                  >
                    {t("sessionManager.contentSearchEnable")}
                  </button>
                </div>
              )}
              <CardContent className="flex-1 min-h-0 p-0">
                <ScrollArea className="h-full">
                  <SessionList
                    isLoading={isLoading}
                    filteredSessions={filteredSessions}
                    groupedSessions={groupedSessions}
                    listViewMode={listViewMode}
                    expandedProviderGroups={expandedProviderGroups}
                    expandedDirectoryGroups={expandedDirectoryGroups}
                    toggleProviderGroup={toggleProviderGroup}
                    toggleDirectoryGroup={toggleDirectoryGroup}
                    selectedKey={selectedKey}
                    setSelectedKey={setSelectedKey}
                    selectionMode={selectionMode}
                    search={search}
                    contentHits={contentHits}
                    costs={sessionCosts}
                    annotations={annotations}
                    selectedSessionKeys={selectedSessionKeys}
                    toggleSessionChecked={toggleSessionChecked}
                    toggleSessionGroupChecked={toggleSessionGroupChecked}
                  />
                </ScrollArea>
              </CardContent>
            </Card>

            {/* 右侧会话详情 */}
            <SessionDetail
              selectedSession={selectedSession}
              selectedKey={selectedKey}
              search={search}
              isDeleting={isDeleting}
              onCopy={handleCopy}
              onResume={handleResume}
              onDelete={(session) => setDeleteTargets([session])}
              annotation={
                selectedSession
                  ? annotationFor(annotations, selectedSession)
                  : undefined
              }
              onSaveAnnotation={(a) => {
                saveAnnotation(a).catch((error: unknown) =>
                  toast.error(extractErrorMessage(error), { error }),
                );
              }}
            />
          </div>
        </div>
      </div>
      <SessionCleanupDialog open={cleanupOpen} onOpenChange={setCleanupOpen} />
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
