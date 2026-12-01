import { openLink } from "@/lib/openLink";
import React, { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Server } from "lucide-react";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";
import {
  useAllMcpServers,
  useToggleMcpApp,
  useDeleteMcpServer,
  useImportMcpFromApps,
} from "@/hooks/useMcp";
import type { McpServer } from "@/types";
import type { AppId } from "@/lib/api/types";
import McpFormModal from "./McpFormModal";
import { ConfirmDialog } from "../ConfirmDialog";
import { Edit3, Trash2, ExternalLink } from "lucide-react";
import { mcpPresets } from "@/config/mcpPresets";
import { toast } from "sonner";
import { MCP_APP_IDS } from "@/config/appConfig";
import { AppCountBar } from "@/components/common/AppCountBar";
import { AppToggleGroup } from "@/components/common/AppToggleGroup";
import { ListItemRow } from "@/components/common/ListItemRow";
import { QueryError, hasBlockingError } from "@/components/common/QueryState";
import {
  MCP_DELETE_SCOPE,
  scheduleUndoableDelete,
  usePendingDeletes,
} from "@/lib/undoableDelete";
import { extractErrorMessage } from "@/utils/errorUtils";
import { Checkbox } from "@/components/ui/checkbox";
import {
  BulkAppToggleMenu,
  ListToolbar,
} from "@/components/common/ListToolbar";
import { useListControls } from "@/hooks/useListControls";

/** Text a server is found by (UX-07). */
export function mcpSearchFields(id: string, server: McpServer) {
  const spec = server.server as Record<string, unknown> | undefined;
  const args = Array.isArray(spec?.args) ? (spec.args as unknown[]) : [];
  return [
    id,
    server.name,
    server.description,
    ...(server.tags ?? []),
    typeof spec?.command === "string" ? spec.command : undefined,
    typeof spec?.url === "string" ? spec.url : undefined,
    ...args.filter((a): a is string => typeof a === "string"),
  ];
}

const mcpEntryId = ([id]: [string, McpServer]) => id;
const mcpEntrySearchFields = ([id, server]: [string, McpServer]) =>
  mcpSearchFields(id, server);

interface UnifiedMcpPanelProps {
  onOpenChange: (open: boolean) => void;
}

export interface UnifiedMcpPanelHandle {
  openAdd: () => void;
  openImport: () => void;
}

const UnifiedMcpPanel = React.forwardRef<
  UnifiedMcpPanelHandle,
  UnifiedMcpPanelProps
>(({ onOpenChange: _onOpenChange }, ref) => {
  const { t } = useTranslation();
  const [isFormOpen, setIsFormOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [confirmDialog, setConfirmDialog] = useState<{
    isOpen: boolean;
    title: string;
    message: string;
    onConfirm: () => void;
  } | null>(null);

  const serversQuery = useAllMcpServers();
  const { data: serversMap, isLoading } = serversQuery;
  const toggleAppMutation = useToggleMcpApp();
  const deleteServerMutation = useDeleteMcpServer();
  const importMutation = useImportMcpFromApps();

  // UX-05: servers in their undo window are hidden
  const pendingDeletes = usePendingDeletes(MCP_DELETE_SCOPE);
  const serverEntries = useMemo((): Array<[string, McpServer]> => {
    if (!serversMap) return [];
    return Object.entries(serversMap).filter(([id]) => !pendingDeletes.has(id));
  }, [serversMap, pendingDeletes]);

  const enabledCounts = useMemo(() => {
    const counts = {
      claude: 0,
      "claude-desktop": 0,
      codex: 0,
      gemini: 0,
      grokbuild: 0,
      opencode: 0,
      openclaw: 0,
      hermes: 0,
    };
    serverEntries.forEach(([_, server]) => {
      for (const app of MCP_APP_IDS) {
        if (server.apps[app]) counts[app]++;
      }
    });
    return counts;
  }, [serverEntries]);

  // UX-07: search + bulk enable/disable per app
  const {
    query,
    setQuery,
    visible: visibleEntries,
    selection,
    runBulk,
    isBulkBusy,
  } = useListControls(serverEntries, mcpEntryId, mcpEntrySearchFields);

  const handleBulkToggle = (app: AppId, enabled: boolean) =>
    runBulk(
      selection.selectedIds.filter(
        (id) => Boolean(serversMap?.[id]?.apps[app]) !== enabled,
      ),
      (serverId) => toggleAppMutation.mutateAsync({ serverId, app, enabled }),
    );

  const handleToggleApp = async (
    serverId: string,
    app: AppId,
    enabled: boolean,
  ) => {
    try {
      await toggleAppMutation.mutateAsync({ serverId, app, enabled });
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  const handleEdit = (id: string) => {
    setEditingId(id);
    setIsFormOpen(true);
  };

  const handleAdd = () => {
    setEditingId(null);
    setIsFormOpen(true);
  };

  const handleImport = async () => {
    try {
      const count = await importMutation.mutateAsync();
      if (count === 0) {
        toast.success(t("mcp.unifiedPanel.noImportFound"), {
          closeButton: true,
        });
      } else {
        toast.success(t("mcp.unifiedPanel.importSuccess", { count }), {
          closeButton: true,
        });
      }
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  React.useImperativeHandle(ref, () => ({
    openAdd: handleAdd,
    openImport: handleImport,
  }));

  const handleDelete = (id: string) => {
    setConfirmDialog({
      isOpen: true,
      title: t("mcp.unifiedPanel.deleteServer"),
      message: t("mcp.unifiedPanel.deleteConfirm", { id }),
      onConfirm: () => {
        setConfirmDialog(null);
        // UX-05: soft delete — hidden now, committed after the undo window
        scheduleUndoableDelete({
          scope: MCP_DELETE_SCOPE,
          id,
          name: serversMap?.[id]?.name || id,
          commit: async () => {
            try {
              await deleteServerMutation.mutateAsync(id);
            } catch (error) {
              toast.error(t("common.error"), {
                description: extractErrorMessage(error) || String(error),
              });
              throw error;
            }
          },
        });
      },
    });
  };

  const handleCloseForm = () => {
    setIsFormOpen(false);
    setEditingId(null);
  };

  return (
    <div className="px-6 flex flex-col flex-1 min-h-0 overflow-hidden">
      <AppCountBar
        totalLabel={t("mcp.serverCount", { count: serverEntries.length })}
        counts={enabledCounts}
        appIds={MCP_APP_IDS}
      />

      {serverEntries.length > 0 && (
        <ListToolbar
          query={query}
          onQueryChange={setQuery}
          placeholder={t("list.searchMcpPlaceholder")}
          searchLabel={t("list.searchMcp")}
          selection={selection}
          bulkActions={
            <BulkAppToggleMenu
              appIds={MCP_APP_IDS}
              onApply={(app, enabled) => void handleBulkToggle(app, enabled)}
              disabled={isBulkBusy}
            />
          }
        />
      )}

      <div className="flex-1 overflow-y-auto overflow-x-hidden pb-24">
        {hasBlockingError(serversQuery) ? (
          <QueryError
            error={serversQuery.error}
            onRetry={serversQuery.refetch}
          />
        ) : isLoading ? (
          <div className="text-center py-12 text-muted-foreground">
            {t("mcp.loading")}
          </div>
        ) : serverEntries.length === 0 ? (
          <div className="text-center py-12">
            <div className="w-16 h-16 mx-auto mb-4 bg-muted rounded-full flex items-center justify-center">
              <Server size={24} className="text-muted-foreground" />
            </div>
            <h3 className="text-lg font-medium text-foreground mb-2">
              {t("mcp.unifiedPanel.noServers")}
            </h3>
            <p className="text-muted-foreground text-sm">
              {t("mcp.emptyDescription")}
            </p>
          </div>
        ) : visibleEntries.length === 0 ? (
          <div className="text-center py-12 text-sm text-muted-foreground">
            {t("list.noMatches")}
          </div>
        ) : (
          <TooltipProvider delayDuration={300}>
            <div className="rounded-xl border border-border-default overflow-hidden">
              {visibleEntries.map(([id, server], index) => (
                <UnifiedMcpListItem
                  key={id}
                  id={id}
                  server={server}
                  onToggleApp={handleToggleApp}
                  onEdit={handleEdit}
                  onDelete={handleDelete}
                  isLast={index === visibleEntries.length - 1}
                  selected={selection.isSelected(id)}
                  onSelectedChange={() => selection.toggle(id)}
                />
              ))}
            </div>
          </TooltipProvider>
        )}
      </div>

      {isFormOpen && (
        <McpFormModal
          editingId={editingId || undefined}
          initialData={
            editingId && serversMap ? serversMap[editingId] : undefined
          }
          existingIds={serversMap ? Object.keys(serversMap) : []}
          defaultFormat="json"
          onSave={async () => {
            setIsFormOpen(false);
            setEditingId(null);
          }}
          onClose={handleCloseForm}
        />
      )}

      {confirmDialog && (
        <ConfirmDialog
          isOpen={confirmDialog.isOpen}
          title={confirmDialog.title}
          message={confirmDialog.message}
          onConfirm={confirmDialog.onConfirm}
          onCancel={() => setConfirmDialog(null)}
        />
      )}
    </div>
  );
});

UnifiedMcpPanel.displayName = "UnifiedMcpPanel";

interface UnifiedMcpListItemProps {
  id: string;
  server: McpServer;
  onToggleApp: (serverId: string, app: AppId, enabled: boolean) => void;
  onEdit: (id: string) => void;
  onDelete: (id: string) => void;
  isLast?: boolean;
  selected?: boolean;
  onSelectedChange?: () => void;
}

const UnifiedMcpListItem: React.FC<UnifiedMcpListItemProps> = ({
  id,
  server,
  onToggleApp,
  onEdit,
  onDelete,
  isLast,
  selected,
  onSelectedChange,
}) => {
  const { t } = useTranslation();
  const name = server.name || id;
  const description = server.description || "";

  const meta = mcpPresets.find((p) => p.id === id);
  const docsUrl = server.docs || meta?.docs;
  const homepageUrl = server.homepage || meta?.homepage;
  const tags = server.tags || meta?.tags;

  const openDocs = async () => {
    const url = docsUrl || homepageUrl;
    if (!url) return;
    await openLink(url);
  };

  return (
    <ListItemRow isLast={isLast}>
      {onSelectedChange && (
        <Checkbox
          aria-label={t("list.selectItem", { name })}
          checked={selected ?? false}
          onCheckedChange={onSelectedChange}
        />
      )}
      <div className="flex-1 min-w-0">
        <div className="flex items-center gap-1.5">
          <span className="font-medium text-sm text-foreground truncate">
            {name}
          </span>
          {docsUrl && (
            <button
              type="button"
              onClick={openDocs}
              className="text-muted-foreground/70 hover:text-foreground shrink-0"
              title={t("mcp.presets.docs")}
            >
              <ExternalLink size={12} />
            </button>
          )}
        </div>
        {description && (
          <p
            className="text-xs text-muted-foreground truncate"
            title={description}
          >
            {description}
          </p>
        )}
        {!description && tags && tags.length > 0 && (
          <p className="text-xs text-muted-foreground/70 truncate">
            {tags.join(", ")}
          </p>
        )}
      </div>

      <AppToggleGroup
        apps={server.apps}
        onToggle={(app, enabled) => onToggleApp(id, app, enabled)}
        appIds={MCP_APP_IDS}
      />

      <div className="flex items-center gap-0.5 shrink-0 opacity-0 group-hover:opacity-100 transition-opacity">
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="h-7 w-7"
          onClick={() => onEdit(id)}
          title={t("common.edit")}
        >
          <Edit3 size={14} />
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="h-7 w-7 hover:text-red-500 hover:bg-red-100 dark:hover:text-red-400 dark:hover:bg-red-500/10"
          onClick={() => onDelete(id)}
          title={t("common.delete")}
        >
          <Trash2 size={14} />
        </Button>
      </div>
    </ListItemRow>
  );
};

export default UnifiedMcpPanel;
