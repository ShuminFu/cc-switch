import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { FolderPlus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { agentConfigApi, settingsApi } from "@/lib/api";
import type { PresetApp, PresetStatus } from "@/lib/api/agentConfig";
import type { LiveChangePreview } from "@/lib/api";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { LiveChangeReviewDialog } from "@/components/ux/LiveChangeReviewDialog";

interface PendingChange {
  presetId: string | null;
  projectDir: string | null;
  preview: LiveChangePreview;
}

/**
 * AG-08: permission presets (Claude `permissions`, Codex `approval_policy` +
 * `sandbox_mode`). Every change is shown as a diff before it is written.
 */
export function PermissionPresetsSection({ app }: { app: PresetApp }) {
  const { t } = useTranslation();
  const [status, setStatus] = useState<PresetStatus | null>(null);
  const [pending, setPending] = useState<PendingChange | null>(null);

  const reload = useCallback(async () => {
    try {
      setStatus(await agentConfigApi.presets());
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  const review = async (presetId: string | null, projectDir: string | null) => {
    try {
      const preview = await agentConfigApi.previewPreset(
        app,
        presetId,
        projectDir,
      );
      setPending({ presetId, projectDir, preview });
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    }
  };

  const applyToProject = async (presetId: string) => {
    const dir = await settingsApi.pickDirectory();
    if (dir) await review(presetId, dir);
  };

  const confirm = async () => {
    if (!pending) return;
    try {
      await agentConfigApi.setPreset(app, pending.presetId, pending.projectDir);
      toast.success(
        pending.presetId
          ? t("agentConfig.presets.applied")
          : t("agentConfig.presets.removed"),
        { closeButton: true },
      );
      setPending(null);
      await reload();
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    }
  };

  const current = app === "claude" ? status?.claudeGlobal : status?.codexGlobal;

  return (
    <section
      aria-labelledby={`agent-presets-${app}`}
      className="rounded-xl border border-border bg-muted/30 p-4"
    >
      <h2 id={`agent-presets-${app}`} className="font-medium">
        {t("agentConfig.presets.title")}
      </h2>
      <p className="mb-3 text-xs text-muted-foreground">
        {app === "claude"
          ? t("agentConfig.presets.claudeHint")
          : t("agentConfig.presets.codexHint")}
      </p>
      <ul className="space-y-2">
        {status?.presets.map((preset) => {
          const active = current === preset.id;
          return (
            <li
              key={preset.id}
              className="flex flex-wrap items-center gap-3 rounded-lg border border-border bg-background/60 p-3"
            >
              <div className="min-w-0 flex-1">
                <div className="text-sm font-medium">
                  {t(`agentConfig.presets.items.${preset.id}.name`)}
                  {active && (
                    <span className="ml-2 rounded bg-primary/10 px-1.5 py-0.5 text-[10px] text-primary">
                      {t("agentConfig.presets.active")}
                    </span>
                  )}
                </div>
                <p className="text-xs text-muted-foreground">
                  {t(`agentConfig.presets.items.${preset.id}.description`)}
                </p>
                {app === "codex" && (
                  <code className="text-[11px] text-muted-foreground">
                    approval_policy = {preset.codexApprovalPolicy} ·
                    sandbox_mode = {preset.codexSandboxMode}
                  </code>
                )}
              </div>
              {active ? (
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => void review(null, null)}
                >
                  {t("agentConfig.presets.remove")}
                </Button>
              ) : (
                <Button size="sm" onClick={() => void review(preset.id, null)}>
                  {t("agentConfig.presets.applyGlobal")}
                </Button>
              )}
              {app === "claude" && (
                <Button
                  variant="outline"
                  size="sm"
                  className="gap-1.5"
                  onClick={() => void applyToProject(preset.id)}
                >
                  <FolderPlus size={14} />
                  {t("agentConfig.presets.applyProject")}
                </Button>
              )}
            </li>
          );
        })}
      </ul>
      {app === "claude" && (status?.projects.length ?? 0) > 0 && (
        <div className="mt-3">
          <h3 className="mb-1 text-sm font-medium">
            {t("agentConfig.presets.projects")}
          </h3>
          <ul className="space-y-1">
            {status?.projects.map((p) => (
              <li
                key={p.projectDir}
                className="flex items-center gap-2 text-xs text-muted-foreground"
              >
                <code className="truncate">{p.projectDir}</code>
                <span>
                  · {t(`agentConfig.presets.items.${p.presetId}.name`)}
                </span>
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={t("agentConfig.presets.remove")}
                  title={t("agentConfig.presets.remove")}
                  onClick={() => void review(null, p.projectDir)}
                >
                  <X size={14} />
                </Button>
              </li>
            ))}
          </ul>
        </div>
      )}
      <LiveChangeReviewDialog
        open={pending !== null}
        title={t("agentConfig.presets.reviewTitle")}
        preview={pending?.preview ?? null}
        onConfirm={() => void confirm()}
        onCancel={() => setPending(null)}
      />
    </section>
  );
}
