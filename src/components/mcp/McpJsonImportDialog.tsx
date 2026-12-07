import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Textarea } from "@/components/ui/textarea";
import { MCP_APP_IDS } from "@/config/appConfig";
import { useImportMcpFromJson } from "@/hooks/useMcp";
import { useSettingsQuery } from "@/lib/query";
import type { AppId } from "@/lib/api/types";
import type { McpImportResult } from "@/lib/api/deeplink";
import { detectMcpServerIds } from "@/utils/mcpJsonImport";
import { extractErrorMessage } from "@/utils/errorUtils";

const JSON_PLACEHOLDER = `{
  "mcpServers": {
    "fetch": { "command": "uvx", "args": ["mcp-server-fetch"] }
  }
}`;

interface McpJsonImportDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Ids already managed by CC Switch: those only gain the selected apps. */
  existingIds: string[];
}

export function McpJsonImportDialog({
  open,
  onOpenChange,
  existingIds,
}: McpJsonImportDialogProps) {
  const { t } = useTranslation();
  const { data: settings } = useSettingsQuery();
  const importMutation = useImportMcpFromJson();

  const [content, setContent] = useState("");
  const [selectedApps, setSelectedApps] = useState<Set<AppId>>(
    () => new Set<AppId>(["claude"]),
  );
  const [result, setResult] = useState<McpImportResult | null>(null);

  const shownApps = useMemo(
    () => MCP_APP_IDS.filter((app) => settings?.visibleApps?.[app] ?? true),
    [settings?.visibleApps],
  );
  const targetApps = shownApps.filter((app) => selectedApps.has(app));

  const detection = useMemo(
    () => (content.trim() ? detectMcpServerIds(content) : null),
    [content],
  );
  const detectedIds = detection && "ids" in detection ? detection.ids : [];
  const existing = useMemo(() => new Set(existingIds), [existingIds]);

  const canImport =
    detectedIds.length > 0 &&
    targetApps.length > 0 &&
    !importMutation.isPending;

  const toggleApp = (app: AppId, checked: boolean) => {
    setSelectedApps((prev) => {
      const next = new Set(prev);
      if (checked) next.add(app);
      else next.delete(app);
      return next;
    });
  };

  const handleImport = async () => {
    try {
      const res = await importMutation.mutateAsync({
        content,
        apps: targetApps,
      });
      const summary = t("mcp.pasteJsonResult", {
        count: res.importedCount,
        failed: res.failed.length,
      });
      if (res.failed.length === 0) {
        toast.success(summary, { closeButton: true });
        onOpenChange(false);
      } else {
        setResult(res);
      }
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle>{t("mcp.pasteJsonTitle")}</DialogTitle>
          <DialogDescription>{t("mcp.pasteJsonHint")}</DialogDescription>
        </DialogHeader>

        <div className="flex-1 space-y-4 overflow-y-auto px-6 py-4">
          <Textarea
            aria-label={t("mcp.pasteJsonTitle")}
            className="font-mono text-xs"
            rows={10}
            value={content}
            placeholder={JSON_PLACEHOLDER}
            onChange={(event) => {
              setContent(event.target.value);
              setResult(null);
            }}
          />

          <div>
            <div className="mb-2 text-sm font-medium text-foreground">
              {t("mcp.form.enabledApps")}
            </div>
            <div className="flex flex-wrap gap-4">
              {shownApps.map((app) => (
                <div key={app} className="flex items-center gap-2">
                  <Checkbox
                    id={`mcp-json-import-${app}`}
                    checked={selectedApps.has(app)}
                    onCheckedChange={(checked) =>
                      toggleApp(app, checked === true)
                    }
                  />
                  <label
                    htmlFor={`mcp-json-import-${app}`}
                    className="cursor-pointer select-none text-sm text-foreground"
                  >
                    {t(`mcp.unifiedPanel.apps.${app}`)}
                  </label>
                </div>
              ))}
            </div>
          </div>

          {detection && "error" in detection && (
            <p className="text-sm text-red-500 dark:text-red-400">
              {t("mcp.pasteJsonInvalid")}
            </p>
          )}

          {detectedIds.length > 0 && (
            <ul className="space-y-1">
              {detectedIds.map((id) => (
                <li
                  key={id}
                  className="flex items-center justify-between gap-2 rounded-md border border-border-default px-3 py-1.5 text-sm"
                >
                  <span className="truncate font-mono">{id}</span>
                  <span className="flex-shrink-0 text-xs text-muted-foreground">
                    {existing.has(id)
                      ? t("mcp.pasteJsonExists")
                      : t("mcp.pasteJsonNew")}
                  </span>
                </li>
              ))}
            </ul>
          )}

          {result && (
            <div
              role="status"
              className="space-y-1 rounded-md border border-yellow-500/30 bg-yellow-500/5 p-3 text-sm"
            >
              <p className="font-medium">
                {t("mcp.pasteJsonResult", {
                  count: result.importedCount,
                  failed: result.failed.length,
                })}
              </p>
              <ul className="space-y-0.5 text-xs text-red-500 dark:text-red-400">
                {result.failed.map((failure) => (
                  <li key={failure.id} className="break-words">
                    <span className="font-mono">{failure.id}</span>:{" "}
                    {failure.error}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>

        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)}>
            {t("common.cancel")}
          </Button>
          <Button onClick={handleImport} disabled={!canImport}>
            {t("mcp.import")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
