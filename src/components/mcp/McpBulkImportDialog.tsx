import React, { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { AlertCircle, Download } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Textarea } from "@/components/ui/textarea";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { AppId } from "@/lib/api/types";
import { DEFAULT_MCP_ENABLED_APPS, MCP_APP_IDS } from "@/config/appConfig";
import { useImportMcpServersJson } from "@/hooks/useMcp";
import {
  extractErrorMessage,
  translateMcpBackendError,
} from "@/utils/errorUtils";
import {
  MAX_MCP_BULK_IMPORT,
  parseMcpServersBundle,
  type McpBundleEntry,
  type McpBundleError,
  type McpBundleIssue,
} from "@/utils/mcpBundle";

interface McpBulkImportDialogProps {
  isOpen: boolean;
  onClose: () => void;
  /** Ids already stored: imported as "merge apps, keep config". */
  existingIds: string[];
}

type TargetApps = Parameters<
  ReturnType<typeof useImportMcpServersJson>["mutateAsync"]
>[0]["apps"];

const McpBulkImportDialog: React.FC<McpBulkImportDialogProps> = ({
  isOpen,
  onClose,
  existingIds,
}) => {
  const { t } = useTranslation();
  const importMutation = useImportMcpServersJson();

  const [text, setText] = useState("");
  // 用户手动勾选/取消的行（按 id 记录）；未记录的行使用默认勾选状态
  // 使用 Map 而非普通对象，避免 "constructor" 等 id 命中原型属性
  const [overrides, setOverrides] = useState<ReadonlyMap<string, boolean>>(
    () => new Map(),
  );
  const [targetApps, setTargetApps] = useState<Set<AppId>>(
    () => new Set(DEFAULT_MCP_ENABLED_APPS),
  );

  const existing = useMemo(() => new Set(existingIds), [existingIds]);
  const parsed = useMemo(() => parseMcpServersBundle(text), [text]);
  const hasText = text.trim().length > 0;

  // 已存在的 id 不使用粘贴的配置（后端只合并应用），因此其配置问题不阻止导入
  const isSelectable = (entry: McpBundleEntry) =>
    existing.has(entry.id) || !entry.issue;
  const isChecked = (entry: McpBundleEntry) =>
    isSelectable(entry) &&
    (overrides.get(entry.id) ?? (!entry.issue && !existing.has(entry.id)));

  const selectedEntries = parsed.servers.filter(isChecked);
  const selectedCount = selectedEntries.length;
  const tooMany = selectedCount > MAX_MCP_BULK_IMPORT;
  const noAppSelected = targetApps.size === 0;

  const errorMessage = (error: McpBundleError): string => {
    switch (error) {
      case "invalidJson":
        return t("mcp.bulkImport.error.invalidJson");
      case "notObject":
        return t("mcp.bulkImport.error.notObject");
      case "noServers":
        return t("mcp.bulkImport.error.noServers");
    }
  };

  const issueMessage = (issue: McpBundleIssue): string => {
    switch (issue) {
      case "invalidId":
        return t("mcp.bulkImport.issue.invalidId");
      case "notObject":
        return t("mcp.bulkImport.issue.notObject");
      case "commandRequired":
        return t("mcp.bulkImport.issue.commandRequired");
      case "urlRequired":
        return t("mcp.bulkImport.issue.urlRequired");
      case "invalidType":
        return t("mcp.bulkImport.issue.invalidType");
    }
  };

  const toggleApp = (app: AppId, checked: boolean) => {
    setTargetApps((prev) => {
      const next = new Set(prev);
      if (checked) next.add(app);
      else next.delete(app);
      return next;
    });
  };

  const handleClose = () => {
    if (importMutation.isPending) return;
    onClose();
  };

  const handleImport = async () => {
    if (selectedCount === 0 || tooMany || importMutation.isPending) return;

    const servers = Object.fromEntries(
      selectedEntries.map((entry) => [entry.id, entry.spec]),
    );
    const apps: TargetApps = {
      claude: targetApps.has("claude"),
      codex: targetApps.has("codex"),
      gemini: targetApps.has("gemini"),
      grokbuild: targetApps.has("grokbuild"),
      opencode: targetApps.has("opencode"),
      hermes: targetApps.has("hermes"),
    };

    try {
      const result = await importMutation.mutateAsync({ servers, apps });
      const ok = result.importedCount;
      const failed = result.failed.length;
      if (failed === 0) {
        toast.success(t("mcp.unifiedPanel.importSuccess", { count: ok }), {
          closeButton: true,
        });
      } else {
        const details = result.failed
          .map(
            ({ id, error }) =>
              `${id}: ${translateMcpBackendError(error, t) || error}`,
          )
          .join("\n");
        toast.warning(t("mcp.bulkImport.summary", { ok, failed }), {
          description: details,
          duration: 10000,
          closeButton: true,
        });
      }
      // 全部失败时保留对话框，方便用户修改后重试
      if (ok > 0) {
        onClose();
      }
    } catch (error) {
      toast.error(t("mcp.bulkImport.failed"), {
        description: extractErrorMessage(error) || undefined,
        duration: 6000,
      });
    }
  };

  return (
    <Dialog open={isOpen} onOpenChange={(open) => !open && handleClose()}>
      <DialogContent className="max-w-2xl max-h-[90vh] flex flex-col">
        <DialogHeader className="space-y-2 border-b-0 bg-transparent pb-0">
          <DialogTitle className="text-lg font-semibold">
            {t("mcp.bulkImport.title")}
          </DialogTitle>
          <DialogDescription className="text-sm text-muted-foreground">
            {t("mcp.bulkImport.hint")}
          </DialogDescription>
        </DialogHeader>

        <div className="flex-1 overflow-y-auto px-6 py-4 space-y-4">
          <div className="space-y-2">
            <label
              htmlFor="mcp-bulk-import-json"
              className="block text-sm font-medium text-foreground"
            >
              {t("mcp.bulkImport.inputLabel")}
            </label>
            <Textarea
              id="mcp-bulk-import-json"
              value={text}
              onChange={(event) => setText(event.target.value)}
              placeholder={t("mcp.bulkImport.placeholder")}
              rows={8}
              className="font-mono text-xs"
            />
            {hasText && parsed.error && (
              <div
                role="alert"
                className="flex items-center gap-2 text-sm text-red-500 dark:text-red-400"
              >
                <AlertCircle size={16} />
                <span>{errorMessage(parsed.error)}</span>
              </div>
            )}
          </div>

          {parsed.servers.length > 0 && (
            <div className="space-y-2">
              <div className="text-sm font-medium text-foreground">
                {t("mcp.bulkImport.preview", {
                  count: parsed.servers.length,
                })}
              </div>
              <ul className="rounded-lg border border-border-default divide-y divide-border-default">
                {parsed.servers.map((entry, index) => {
                  const rowId = `mcp-bulk-import-row-${index}`;
                  const exists = existing.has(entry.id);
                  const selectable = isSelectable(entry);
                  return (
                    <li
                      key={entry.id}
                      className="flex items-start gap-3 px-3 py-2"
                      data-testid="mcp-bulk-import-row"
                    >
                      <Checkbox
                        id={rowId}
                        checked={isChecked(entry)}
                        disabled={!selectable}
                        onCheckedChange={(checked) =>
                          setOverrides((prev) =>
                            new Map(prev).set(entry.id, checked === true),
                          )
                        }
                        className="mt-0.5"
                      />
                      <div className="min-w-0 flex-1 space-y-0.5">
                        <label
                          htmlFor={rowId}
                          className="block truncate font-mono text-sm text-foreground"
                        >
                          {entry.id || '""'}
                        </label>
                        {exists ? (
                          <p className="text-xs text-muted-foreground">
                            {noAppSelected
                              ? t("mcp.bulkImport.existingUnchanged")
                              : t("mcp.bulkImport.existing")}
                          </p>
                        ) : (
                          entry.issue && (
                            <p className="text-xs text-red-500 dark:text-red-400">
                              {issueMessage(entry.issue)}
                            </p>
                          )
                        )}
                        {entry.hasInputPlaceholder && !exists && (
                          <p className="text-xs text-amber-600 dark:text-amber-400">
                            {t("mcp.bulkImport.inputPlaceholderWarning")}
                          </p>
                        )}
                      </div>
                    </li>
                  );
                })}
              </ul>
            </div>
          )}

          <div className="space-y-2">
            <div className="text-sm font-medium text-foreground">
              {t("mcp.bulkImport.targetApps")}
            </div>
            <div className="flex flex-wrap gap-4">
              {MCP_APP_IDS.map((app) => (
                <div key={app} className="flex items-center gap-2">
                  <Checkbox
                    id={`mcp-bulk-import-app-${app}`}
                    checked={targetApps.has(app)}
                    onCheckedChange={(checked) =>
                      toggleApp(app, checked === true)
                    }
                  />
                  <label
                    htmlFor={`mcp-bulk-import-app-${app}`}
                    className="text-sm text-foreground cursor-pointer select-none"
                  >
                    {t(`mcp.unifiedPanel.apps.${app}`)}
                  </label>
                </div>
              ))}
            </div>
            {noAppSelected && (
              <p className="text-xs text-muted-foreground">
                {t("mcp.bulkImport.noAppsHint")}
              </p>
            )}
          </div>

          {tooMany && (
            <p className="text-sm text-red-500 dark:text-red-400">
              {t("mcp.bulkImport.tooMany", { max: MAX_MCP_BULK_IMPORT })}
            </p>
          )}
        </div>

        <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button
            variant="outline"
            onClick={handleClose}
            disabled={importMutation.isPending}
          >
            {t("common.cancel")}
          </Button>
          <Button
            variant="mcp"
            onClick={() => void handleImport()}
            disabled={
              selectedCount === 0 || tooMany || importMutation.isPending
            }
          >
            <Download className="h-4 w-4" />
            {importMutation.isPending
              ? t("mcp.bulkImport.importing")
              : t("mcp.bulkImport.import", { count: selectedCount })}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};

export default McpBulkImportDialog;
