import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import type { McpImportConflict } from "@/lib/api/mcp";
import type { McpServer } from "@/types";

interface Props {
  conflicts: McpImportConflict[];
  servers: Record<string, McpServer> | undefined;
  onUseLive: (server: McpServer) => Promise<void>;
  onClose: () => void;
}

/**
 * MCP 导入冲突（MCP-11）：同 id 的服务器在应用的 live 配置与 CC Switch 中定义不同。
 * 默认保留 CC Switch 中的定义；可逐项改用 live 中的定义。
 */
export function McpImportConflictsDialog({
  conflicts,
  servers,
  onUseLive,
  onClose,
}: Props) {
  const { t } = useTranslation();
  const [resolved, setResolved] = useState<Set<string>>(new Set());
  const [pending, setPending] = useState<string | null>(null);
  const key = (c: McpImportConflict) => `${c.app}:${c.id}`;

  const applyLive = async (c: McpImportConflict) => {
    const existing = servers?.[c.id];
    if (!existing) return;
    setPending(key(c));
    try {
      await onUseLive({ ...existing, server: c.live as McpServer["server"] });
      setResolved((prev) => new Set(prev).add(key(c)));
    } finally {
      setPending(null);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-2xl" zIndex="alert">
        <DialogHeader>
          <DialogTitle>{t("mcp.importConflicts.title")}</DialogTitle>
          <DialogDescription>
            {t("mcp.importConflicts.description")}
          </DialogDescription>
        </DialogHeader>
        <div className="max-h-[50vh] space-y-3 overflow-y-auto px-6 py-2">
          {conflicts.map((c) => (
            <div
              key={key(c)}
              className="rounded-lg border border-border/60 p-3 text-xs"
            >
              <div className="mb-2 flex items-center justify-between gap-2">
                <span className="font-medium">
                  {c.id}{" "}
                  <span className="text-muted-foreground">({c.app})</span>
                </span>
                {resolved.has(key(c)) ? (
                  <span className="text-emerald-600 dark:text-emerald-400">
                    {t("mcp.importConflicts.usedLive")}
                  </span>
                ) : (
                  <Button
                    size="sm"
                    variant="outline"
                    className="h-7 px-2 text-xs"
                    disabled={pending !== null}
                    onClick={() => void applyLive(c)}
                  >
                    {t("mcp.importConflicts.useLive")}
                  </Button>
                )}
              </div>
              <div className="grid grid-cols-2 gap-2">
                <div>
                  <div className="mb-1 text-muted-foreground">
                    {t("mcp.importConflicts.stored")}
                  </div>
                  <pre className="max-h-40 overflow-auto rounded bg-muted/50 p-2">
                    {JSON.stringify(c.existing, null, 2)}
                  </pre>
                </div>
                <div>
                  <div className="mb-1 text-muted-foreground">
                    {t("mcp.importConflicts.live")}
                  </div>
                  <pre className="max-h-40 overflow-auto rounded bg-muted/50 p-2">
                    {JSON.stringify(c.live, null, 2)}
                  </pre>
                </div>
              </div>
            </div>
          ))}
        </div>
        <DialogFooter>
          <Button onClick={onClose}>{t("mcp.importConflicts.done")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
