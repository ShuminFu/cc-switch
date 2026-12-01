import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { MessageSquare } from "lucide-react";
import { useSessionsQuery } from "@/lib/query";
import { sessionsApi } from "@/lib/api";
import { Card, CardHeader, CardContent } from "@/components/ui/card";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { TooltipProvider } from "@/components/ui/tooltip";
import { queryKeys } from "@/lib/query/keys";
import { SessionDetail } from "./SessionDetail";
import { SessionList } from "./SessionList";
import { SessionSettingsDialog } from "./SessionSettingsDialog";
import { SessionToolbar } from "./SessionToolbar";
import { useSessionDeletion } from "./useSessionDeletion";
import { useSessionFilter, type ProviderFilter } from "./useSessionFilter";
import { useSessionPersistence } from "./useSessionPersistence";
import { useSessionSelection } from "./useSessionSelection";
import { formatSessionTitle, getSessionKey } from "./utils";

export function SessionManagerPage({
  appId,
  initialSessionKey,
}: {
  appId: string;
  /** Selected on mount, e.g. a global search result (CCS-726). */
  initialSessionKey?: string;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data, isLoading, refetch, dataUpdatedAt } = useSessionsQuery();
  const sessions = useMemo(() => data ?? [], [data]);
  // Per-provider scan status: a failed source is reported on its own and
  // does not hide the other providers' sessions.
  const { data: scanStatus = [] } = useQuery({
    queryKey: queryKeys.sessionScanStatus(dataUpdatedAt),
    queryFn: () => sessionsApi.getScanStatus(),
    enabled: !isLoading,
  });
  const failedScans = scanStatus.filter((status) => status.error);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [selectedKey, setSelectedKey] = useState<string | null>(
    initialSessionKey ?? null,
  );

  const {
    search,
    setSearch,
    providerFilter,
    setProviderFilter,
    searchSnippets,
    filteredSessions,
  } = useSessionFilter(sessions, appId as ProviderFilter, dataUpdatedAt);
  const persistence = useSessionPersistence(sessions, isLoading);
  const selection = useSessionSelection(sessions, filteredSessions);
  const deletion = useSessionDeletion(selection.removeKeys);
  const { deleteTargets } = deletion;

  useEffect(() => {
    // Keep a preselected session (initialSessionKey) until the list loads.
    if (isLoading) return;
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
  }, [filteredSessions, selectedKey, isLoading]);

  const selectedSession = useMemo(() => {
    if (!selectedKey) return null;
    return (
      filteredSessions.find(
        (session) => getSessionKey(session) === selectedKey,
      ) || null
    );
  }, [filteredSessions, selectedKey]);

  const openBatchDeleteDialog = () => {
    if (selection.selectedDeletableSessions.length === 0) return;
    deletion.requestDelete(selection.selectedDeletableSessions);
  };

  const isBatch = Boolean(deleteTargets && deleteTargets.length > 1);

  return (
    <TooltipProvider>
      <div
        className="mx-auto px-4 sm:px-6 flex flex-col h-full min-h-0"
        onWheel={(e) => e.stopPropagation()}
      >
        <div className="flex-1 overflow-hidden flex flex-col gap-4">
          {/* Two panes: session list and session detail */}
          <div className="flex-1 overflow-hidden grid gap-4 md:grid-cols-[320px_1fr]">
            <Card className="flex flex-col flex-1 min-h-0 overflow-hidden">
              <CardHeader className="py-2 px-3 border-b">
                <SessionToolbar
                  search={search}
                  onSearchChange={setSearch}
                  sessionCount={filteredSessions.length}
                  selection={selection}
                  listViewMode={persistence.listViewMode}
                  onListViewModeChange={persistence.setListViewMode}
                  onCollapseAllGroups={persistence.collapseAllGroups}
                  providerFilter={providerFilter}
                  onProviderFilterChange={setProviderFilter}
                  onOpenSettings={() => setSettingsOpen(true)}
                  onRefresh={() => void refetch()}
                  onBatchDelete={openBatchDeleteDialog}
                  isDeleting={deletion.isDeleting}
                  isBatchDeleting={deletion.isBatchDeleting}
                />
              </CardHeader>
              <CardContent className="flex-1 min-h-0 p-0">
                <SessionList
                  sessions={filteredSessions}
                  failedScans={failedScans}
                  isLoading={isLoading}
                  listViewMode={persistence.listViewMode}
                  expandedProviderGroups={persistence.expandedProviderGroups}
                  expandedDirectoryGroups={persistence.expandedDirectoryGroups}
                  toggleProviderGroup={persistence.toggleProviderGroup}
                  toggleDirectoryGroup={persistence.toggleDirectoryGroup}
                  selection={selection}
                  selectedKey={selectedKey}
                  onSelect={setSelectedKey}
                  search={search}
                  searchSnippets={searchSnippets}
                />
              </CardContent>
            </Card>

            <Card className="flex flex-col overflow-hidden min-h-0">
              {!selectedSession ? (
                <div className="flex-1 flex flex-col items-center justify-center text-muted-foreground p-8">
                  <MessageSquare className="size-12 mb-3 opacity-30" />
                  <p className="text-sm">{t("sessionManager.selectSession")}</p>
                </div>
              ) : (
                <SessionDetail
                  session={selectedSession}
                  search={search}
                  isDeleting={deletion.isDeleting}
                  onDelete={(session) => deletion.requestDelete([session])}
                />
              )}
            </Card>
          </div>
        </div>
      </div>
      <SessionSettingsDialog
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        onSaved={() => {
          // The settings choose which session sources are scanned.
          void queryClient.invalidateQueries({
            queryKey: queryKeys.sessionManagerSettings,
          });
          void queryClient.invalidateQueries({ queryKey: queryKeys.sessions });
        }}
      />
      <ConfirmDialog
        isOpen={Boolean(deleteTargets)}
        title={
          isBatch
            ? t("sessionManager.batchDeleteConfirmTitle")
            : t("sessionManager.deleteConfirmTitle")
        }
        message={
          isBatch
            ? t("sessionManager.batchDeleteConfirmMessage", {
                count: deleteTargets!.length,
              })
            : deleteTargets?.[0]
              ? t("sessionManager.deleteConfirmMessage", {
                  title: formatSessionTitle(deleteTargets[0]),
                  sessionId: deleteTargets[0].sessionId,
                })
              : ""
        }
        confirmText={
          isBatch
            ? t("sessionManager.batchDeleteConfirmAction")
            : t("sessionManager.deleteConfirmAction")
        }
        cancelText={t("common.cancel")}
        variant="destructive"
        onConfirm={() => void deletion.confirmDelete()}
        onCancel={deletion.cancelDelete}
      />
    </TooltipProvider>
  );
}
