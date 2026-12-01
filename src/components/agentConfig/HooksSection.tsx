import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Edit3, Play, Plus, Trash2, Download } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { agentConfigApi } from "@/lib/api";
import type {
  HookRunResult,
  HooksOverview,
  LiveHook,
  ManagedHook,
} from "@/lib/api/agentConfig";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { HookEditor } from "./HookEditor";

/** AG-05: Claude Code hooks, kept across provider switches. */
export function HooksSection() {
  const { t } = useTranslation();
  const [data, setData] = useState<HooksOverview | null>(null);
  const [editing, setEditing] = useState<ManagedHook | null>(null);
  const [result, setResult] = useState<{
    id: string;
    run: HookRunResult;
  } | null>(null);

  const reload = useCallback(async () => {
    try {
      setData(await agentConfigApi.hooks());
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  const act = async (
    fn: () => Promise<unknown>,
    success?: string,
  ): Promise<boolean> => {
    try {
      await fn();
      if (success) toast.success(success, { closeButton: true });
      await reload();
      return true;
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
      return false;
    }
  };

  const test = async (hook: ManagedHook) => {
    try {
      const run = await agentConfigApi.testHook({
        event: hook.event,
        matcher: hook.matcher ?? null,
        command: hook.command,
        timeout: hook.timeout ?? null,
      });
      setResult({ id: hook.id, run });
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    }
  };

  const newHook = (): ManagedHook => ({
    id: "",
    event: "PreToolUse",
    matcher: "Bash",
    command: "",
    enabled: true,
  });

  return (
    <section
      aria-labelledby="agent-hooks-title"
      className="rounded-xl border border-border bg-muted/30 p-4"
    >
      <header className="mb-3 flex items-center justify-between gap-2">
        <div>
          <h2 id="agent-hooks-title" className="font-medium">
            {t("agentConfig.hooks.title")}
          </h2>
          <p className="text-xs text-muted-foreground">
            {t("agentConfig.hooks.description", {
              path: data?.settingsPath ?? "~/.claude/settings.json",
            })}
          </p>
        </div>
        <Button
          size="sm"
          className="gap-1.5"
          onClick={() => setEditing(newHook())}
        >
          <Plus size={14} />
          {t("agentConfig.hooks.add")}
        </Button>
      </header>

      {editing && (
        <HookEditor
          hook={editing}
          events={data?.events ?? []}
          onCancel={() => setEditing(null)}
          onSave={async (hook) => {
            const ok = await act(
              () => agentConfigApi.upsertHook(hook),
              t("agentConfig.hooks.saved"),
            );
            if (ok) setEditing(null);
          }}
        />
      )}

      {data && data.managed.length === 0 && !editing && (
        <p className="text-sm text-muted-foreground">
          {t("agentConfig.hooks.empty")}
        </p>
      )}

      <ul className="space-y-2">
        {data?.managed.map((hook) => (
          <li
            key={hook.id}
            className="rounded-lg border border-border bg-background/60 p-3"
          >
            <div className="flex items-center gap-3">
              <Switch
                checked={hook.enabled}
                aria-label={t("agentConfig.hooks.enabled")}
                onCheckedChange={(v) =>
                  void act(() => agentConfigApi.setHookEnabled(hook.id, v))
                }
              />
              <div className="min-w-0 flex-1">
                <div className="text-sm font-medium">
                  {hook.event}
                  {hook.matcher ? ` · ${hook.matcher}` : ""}
                </div>
                <code className="block truncate text-xs text-muted-foreground">
                  {hook.command}
                </code>
              </div>
              <Button
                variant="ghost"
                size="icon"
                title={t("agentConfig.hooks.test")}
                aria-label={t("agentConfig.hooks.test")}
                onClick={() => void test(hook)}
              >
                <Play size={16} />
              </Button>
              <Button
                variant="ghost"
                size="icon"
                title={t("common.edit")}
                aria-label={t("common.edit")}
                onClick={() => setEditing(hook)}
              >
                <Edit3 size={16} />
              </Button>
              <Button
                variant="ghost"
                size="icon"
                title={t("common.delete")}
                aria-label={t("common.delete")}
                onClick={() =>
                  void act(
                    () => agentConfigApi.deleteHook(hook.id),
                    t("agentConfig.hooks.deleted"),
                  )
                }
              >
                <Trash2 size={16} />
              </Button>
            </div>
            {result?.id === hook.id && (
              <div className="mt-2 rounded bg-muted p-2 text-xs">
                <div>
                  {result.run.timedOut
                    ? t("agentConfig.hooks.timedOut")
                    : t("agentConfig.hooks.exitCode", {
                        code: result.run.exitCode ?? "?",
                        ms: result.run.durationMs,
                      })}
                  {result.run.blocking &&
                    ` · ${t("agentConfig.hooks.blocking")}`}
                </div>
                {result.run.stdout && (
                  <pre className="mt-1 whitespace-pre-wrap">
                    {result.run.stdout}
                  </pre>
                )}
                {result.run.stderr && (
                  <pre className="mt-1 whitespace-pre-wrap text-red-600 dark:text-red-400">
                    {result.run.stderr}
                  </pre>
                )}
              </div>
            )}
          </li>
        ))}
      </ul>

      {data && data.unmanaged.length > 0 && (
        <div className="mt-4">
          <h3 className="mb-1 text-sm font-medium">
            {t("agentConfig.hooks.unmanaged")}
          </h3>
          <p className="mb-2 text-xs text-muted-foreground">
            {t("agentConfig.hooks.unmanagedHint")}
          </p>
          <ul className="space-y-2">
            {data.unmanaged.map((hook: LiveHook, i) => (
              <li
                key={`${hook.event}-${hook.matcher ?? ""}-${i}`}
                className="flex items-center gap-3 rounded-lg border border-dashed border-border p-3"
              >
                <div className="min-w-0 flex-1">
                  <div className="text-sm">
                    {hook.event}
                    {hook.matcher ? ` · ${hook.matcher}` : ""}
                  </div>
                  <code className="block truncate text-xs text-muted-foreground">
                    {hook.command}
                  </code>
                </div>
                <Button
                  variant="outline"
                  size="sm"
                  className="gap-1.5"
                  onClick={() =>
                    void act(
                      () => agentConfigApi.adoptHook(hook),
                      t("agentConfig.hooks.adopted"),
                    )
                  }
                >
                  <Download size={14} />
                  {t("agentConfig.hooks.adopt")}
                </Button>
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}
