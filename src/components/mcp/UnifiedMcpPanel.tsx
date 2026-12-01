import React, { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ListChecks, Server } from "lucide-react";
import { Checkbox } from "@/components/ui/checkbox";
import { BulkListActionBar } from "@/components/common/BulkListActionBar";
import {
  useBulkListActions,
  useBulkSelection,
} from "@/hooks/useBulkListActions";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";
import {
  useAllMcpServers,
  useToggleMcpApp,
  useDeleteMcpServer,
  useImportMcpFromApps,
  useUpsertMcpServer,
} from "@/hooks/useMcp";
import type { McpServer } from "@/types";
import type { AppId } from "@/lib/api/types";
import McpFormModal from "./McpFormModal";
import { ConfirmDialog } from "../ConfirmDialog";
import { McpImportConflictsDialog } from "./McpImportConflictsDialog";
import { McpHealthCheck } from "./McpHealthCheck";
import { McpRegistryDialog } from "./McpRegistryDialog";
import { McpSharedSecretsDialog } from "./McpSharedSecretsDialog";
import type {
  McpRegistryEntry,
  McpRegistryInstallOption,
} from "@/lib/api/bindings/mcp";
import { mcpApi, type McpImportConflict } from "@/lib/api/mcp";
import { Edit3, Trash2, ExternalLink } from "lucide-react";
import { settingsApi } from "@/lib/api";
import { mcpPresets } from "@/config/mcpPresets";
import { toast } from "sonner";
import { MCP_APP_IDS } from "@/config/appConfig";
import { AppCountBar } from "@/components/common/AppCountBar";
import { AppToggleGroup } from "@/components/common/AppToggleGroup";
import { ListItemRow } from "@/components/common/ListItemRow";

interface UnifiedMcpPanelProps {
  onOpenChange: (open: boolean) => void;
}

export interface UnifiedMcpPanelHandle {
  openAdd: () => void;
  openImport: () => void;
  openRegistry: () => void;
  openSharedSecrets: () => void;
}

const UnifiedMcpPanel = React.forwardRef<
  UnifiedMcpPanelHandle,
  UnifiedMcpPanelProps
>(({ onOpenChange: _onOpenChange }, ref) => {
  const { t } = useTranslation();
  const [isFormOpen, setIsFormOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [registryOpen, setRegistryOpen] = useState(false);
  const [sharedSecretsOpen, setSharedSecretsOpen] = useState(false);
  // 从 Registry 选中的安装项，预填到新增表单（MCP-F3）
  const [prefill, setPrefill] = useState<McpServer | null>(null);
  const [confirmDialog, setConfirmDialog] = useState<{
    isOpen: boolean;
    title: string;
    message: string;
    onConfirm: () => void;
  } | null>(null);

  const { data: serversMap, isLoading } = useAllMcpServers();
  const toggleAppMutation = useToggleMcpApp();
  const deleteServerMutation = useDeleteMcpServer();
  const importMutation = useImportMcpFromApps();
  const upsertMutation = useUpsertMcpServer();
  const [importConflicts, setImportConflicts] = useState<
    McpImportConflict[] | null
  >(null);

  const serverEntries = useMemo((): Array<[string, McpServer]> => {
    if (!serversMap) return [];
    return Object.entries(serversMap);
  }, [serversMap]);

  // 批量操作（UX-F4）：按应用启用/停用、删除（8 秒内可撤销）
  const serverIds = useMemo(
    () => serverEntries.map(([id]) => id),
    [serverEntries],
  );
  const selection = useBulkSelection(serverIds);
  const bulk = useBulkListActions<McpServer>({
    kind: "mcp",
    setApp: (server, app, enabled) =>
      toggleAppMutation.mutateAsync({ serverId: server.id, app, enabled }),
    remove: (server) => deleteServerMutation.mutateAsync(server.id),
    restore: (server) => upsertMutation.mutateAsync(server),
  });
  const selectedServers = serverEntries
    .filter(([id]) => selection.isSelected(id))
    .map(([id, server]) => ({ ...server, id }));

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
    setPrefill(null);
    setIsFormOpen(true);
  };

  const handleRegistryInstall = (
    entry: McpRegistryEntry,
    option: McpRegistryInstallOption,
  ) => {
    if (!option.spec) return;
    const ids = new Set(serversMap ? Object.keys(serversMap) : []);
    let id = entry.suggestedId;
    for (let i = 1; ids.has(id); i++) id = `${entry.suggestedId}-${i}`;
    // apps 留空：表单按新增服务器的默认应用勾选
    setPrefill({
      id,
      name: entry.title || entry.suggestedId,
      server: option.spec,
      description: entry.description ?? undefined,
      homepage: entry.websiteUrl ?? undefined,
      docs: entry.repositoryUrl ?? undefined,
      tags: ["registry"],
    } as McpServer);
    setRegistryOpen(false);
    setEditingId(null);
    setIsFormOpen(true);
  };

  const handleImport = async () => {
    try {
      const count = await importMutation.mutateAsync();
      // 已存在但定义不同的服务器不会被覆盖：列出来让用户决定（MCP-11）
      const conflicts = await mcpApi.importConflicts().catch(() => []);
      if (conflicts.length > 0) {
        setImportConflicts(conflicts);
      }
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
    openRegistry: () => setRegistryOpen(true),
    openSharedSecrets: () => setSharedSecretsOpen(true),
  }));

  const handleDelete = (id: string) => {
    setConfirmDialog({
      isOpen: true,
      title: t("mcp.unifiedPanel.deleteServer"),
      message: t("mcp.unifiedPanel.deleteConfirm", { id }),
      onConfirm: async () => {
        // 删除前保留完整定义，供 toast 上的"撤销"原样恢复（UX-12）
        const deleted = serversMap?.[id];
        try {
          await deleteServerMutation.mutateAsync(id);
          setConfirmDialog(null);
          toast.success(t("common.success"), {
            closeButton: true,
            duration: deleted ? 8000 : undefined,
            action: deleted
              ? {
                  label: t("common.undo"),
                  onClick: () => {
                    upsertMutation.mutateAsync(deleted).catch((error) =>
                      toast.error(t("notifications.undoFailed"), {
                        description: String(error),
                      }),
                    );
                  },
                }
              : undefined,
          });
        } catch (error) {
          toast.error(t("common.error"), { description: String(error) });
        }
      },
    });
  };

  const handleCloseForm = () => {
    setIsFormOpen(false);
    setEditingId(null);
    setPrefill(null);
  };

  return (
    <div className="px-6 flex flex-col flex-1 min-h-0 overflow-hidden">
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <AppCountBar
            totalLabel={t("mcp.serverCount", { count: serverEntries.length })}
            counts={enabledCounts}
            appIds={MCP_APP_IDS}
          />
        </div>
        {serverEntries.length > 0 && (
          <Button
            type="button"
            variant={selection.active ? "secondary" : "outline"}
            size="sm"
            className="mt-4 h-7 gap-1 text-xs"
            aria-pressed={selection.active}
            onClick={() => selection.setActive(!selection.active)}
          >
            <ListChecks size={12} aria-hidden />
            {t("bulkList.select")}
          </Button>
        )}
      </div>

      {selection.active && serverEntries.length > 0 && (
        <BulkListActionBar
          kind="mcp"
          selectedNames={selectedServers.map((s) => s.name || s.id)}
          appIds={MCP_APP_IDS}
          allSelected={selection.allSelected}
          pending={bulk.pending}
          onToggleSelectAll={selection.toggleAll}
          onExit={() => selection.setActive(false)}
          onSetApp={(app, enabled) =>
            bulk.setAppForMany(selectedServers, app, enabled)
          }
          onDelete={() => bulk.deleteMany(selectedServers)}
        />
      )}

      <div className="flex-1 overflow-y-auto overflow-x-hidden pb-24">
        {isLoading ? (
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
        ) : (
          <TooltipProvider delayDuration={300}>
            <div className="rounded-xl border border-border-default overflow-hidden">
              {serverEntries.map(([id, server], index) => (
                <UnifiedMcpListItem
                  key={id}
                  id={id}
                  server={server}
                  onToggleApp={handleToggleApp}
                  onEdit={handleEdit}
                  onDelete={handleDelete}
                  selectable={selection.active}
                  selected={selection.isSelected(id)}
                  onSelectedChange={(checked) => selection.toggle(id, checked)}
                  isLast={index === serverEntries.length - 1}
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
            editingId && serversMap
              ? serversMap[editingId]
              : (prefill ?? undefined)
          }
          existingIds={serversMap ? Object.keys(serversMap) : []}
          defaultFormat="json"
          onSave={async () => {
            setIsFormOpen(false);
            setEditingId(null);
            setPrefill(null);
          }}
          onClose={handleCloseForm}
        />
      )}

      {registryOpen && (
        <McpRegistryDialog
          onInstall={handleRegistryInstall}
          onClose={() => setRegistryOpen(false)}
        />
      )}

      {sharedSecretsOpen && (
        <McpSharedSecretsDialog onClose={() => setSharedSecretsOpen(false)} />
      )}

      {importConflicts && (
        <McpImportConflictsDialog
          conflicts={importConflicts}
          servers={serversMap}
          onUseLive={async (server) => {
            await upsertMutation.mutateAsync(server);
          }}
          onClose={() => setImportConflicts(null)}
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
  selectable?: boolean;
  selected?: boolean;
  onSelectedChange?: (checked: boolean) => void;
  isLast?: boolean;
}

const UnifiedMcpListItem: React.FC<UnifiedMcpListItemProps> = ({
  id,
  server,
  onToggleApp,
  onEdit,
  onDelete,
  selectable,
  selected,
  onSelectedChange,
  isLast,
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
    try {
      await settingsApi.openExternal(url);
    } catch {
      // ignore
    }
  };

  return (
    <ListItemRow isLast={isLast}>
      {selectable && (
        <Checkbox
          checked={!!selected}
          onCheckedChange={(checked) => onSelectedChange?.(checked === true)}
          aria-label={t("bulkList.selectItem", { name })}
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
              className="text-muted-foreground/60 hover:text-foreground flex-shrink-0"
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
          <p className="text-xs text-muted-foreground/60 truncate">
            {tags.join(", ")}
          </p>
        )}
      </div>

      <McpHealthCheck serverId={id} />

      <AppToggleGroup
        apps={server.apps}
        onToggle={(app, enabled) => onToggleApp(id, app, enabled)}
        appIds={MCP_APP_IDS}
      />

      <div className="flex items-center gap-0.5 flex-shrink-0 opacity-0 group-hover:opacity-100 transition-opacity">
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
