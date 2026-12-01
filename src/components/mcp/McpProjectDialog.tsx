import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { FolderOpen } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { toast } from "@/lib/toast";
import { settingsApi } from "@/lib/api";
import {
  mcpProjectApi,
  type ProjectMcpApp,
  type ProjectMcpState,
} from "@/lib/api/mcpRegistry";
import type { McpServer } from "@/types";

interface McpProjectDialogProps {
  servers: Array<[string, McpServer]>;
  onClose: () => void;
}

const APPS: Array<{ app: ProjectMcpApp; file: string }> = [
  { app: "claude", file: ".mcp.json" },
  { app: "gemini", file: ".gemini/settings.json" },
];

/**
 * EX-02: enable MCP servers for one repository. CC Switch writes them into
 * the project's `.mcp.json` (Claude Code) and `.gemini/settings.json`
 * (Gemini CLI) with secrets as `${VAR}` references; servers added to those
 * files by hand are listed but never changed.
 */
export function McpProjectDialog({ servers, onClose }: McpProjectDialogProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [projectDir, setProjectDir] = useState("");
  const [busy, setBusy] = useState(false);
  const queryKey = ["mcp", "project", projectDir];
  const { data, error } = useQuery({
    queryKey,
    queryFn: () => mcpProjectApi.get(projectDir),
    enabled: projectDir.length > 0,
    retry: false,
  });

  const choose = async () => {
    const dir = await settingsApi.pickDirectory(projectDir || undefined);
    if (dir) setProjectDir(dir);
  };

  const toggle = async (app: ProjectMcpApp, id: string, on: boolean) => {
    if (!data) return;
    const current = data[app].filter((e) => e.managed).map((e) => e.id);
    const next = on ? [...current, id] : current.filter((x) => x !== id);
    setBusy(true);
    try {
      const state: ProjectMcpState = await mcpProjectApi.set(
        projectDir,
        app,
        next,
      );
      queryClient.setQueryData(queryKey, state);
    } catch (e) {
      toast.error(t("mcp.project.saveFailed"), { error: e });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(next) => !next && onClose()}>
      <DialogContent className="max-w-3xl">
        <DialogHeader>
          <DialogTitle>{t("mcp.project.title")}</DialogTitle>
          <DialogDescription>{t("mcp.project.description")}</DialogDescription>
        </DialogHeader>
        <div className="space-y-4 px-6 py-4">
          <div className="flex items-center gap-2">
            <Input
              readOnly
              value={projectDir}
              placeholder={t("mcp.project.noFolder")}
              aria-label={t("mcp.project.folder")}
            />
            <Button variant="outline" size="sm" onClick={choose}>
              <FolderOpen size={14} className="mr-1" />
              {t("mcp.project.choose")}
            </Button>
          </div>
          {error && <p className="text-sm text-destructive">{String(error)}</p>}
          {data && (
            <div className="grid gap-4 sm:grid-cols-2">
              {APPS.map(({ app, file }) => {
                const entries = data[app];
                const handWritten = entries.filter((e) => !e.managed);
                return (
                  <section key={app} className="space-y-2">
                    <h4 className="text-sm font-medium">
                      {t(`mcp.project.app.${app}`)}{" "}
                      <code className="text-xs text-muted-foreground">
                        {file}
                      </code>
                    </h4>
                    <ul className="max-h-[40vh] space-y-1 overflow-y-auto">
                      {servers.map(([id, server]) => {
                        const checked = entries.some(
                          (e) => e.id === id && e.managed,
                        );
                        const taken = handWritten.some((e) => e.id === id);
                        const inputId = `project-${app}-${id}`;
                        return (
                          <li key={id} className="flex items-center gap-2">
                            <Checkbox
                              id={inputId}
                              checked={checked}
                              disabled={busy || taken}
                              onCheckedChange={(on: boolean) =>
                                void toggle(app, id, on)
                              }
                            />
                            <label htmlFor={inputId} className="text-sm">
                              {server.name || id}
                            </label>
                          </li>
                        );
                      })}
                    </ul>
                    {handWritten.length > 0 && (
                      <p className="text-xs text-muted-foreground">
                        {t("mcp.project.handWritten", {
                          names: handWritten.map((e) => e.id).join(", "),
                        })}
                      </p>
                    )}
                  </section>
                );
              })}
            </div>
          )}
          {data && data.requiredEnv.length > 0 && (
            <div className="rounded-lg border border-border-default p-3 text-sm">
              <p>{t("mcp.project.requiredEnv")}</p>
              <code className="mt-1 block text-xs" data-testid="project-env">
                {data.requiredEnv.join(" ")}
              </code>
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
