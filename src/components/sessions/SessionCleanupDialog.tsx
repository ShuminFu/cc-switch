import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { toast } from "@/lib/toast";
import { uxApi } from "@/lib/api/ux";
import {
  sessionsApi,
  type CleanupCandidate,
  type CleanupPlan,
} from "@/lib/api/sessions";
import { extractErrorMessage } from "@/utils/errorUtils";
import { UNDO_TOAST_DURATION } from "@/lib/trashUndo";
import { formatTimestamp, getProviderLabel } from "./utils";

/** Apps whose sessions are files and can be moved to the trash. */
export const CLEANUP_PROVIDERS = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
] as const;

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}

const candidateKey = (c: CleanupCandidate) =>
  `${c.providerId}:${c.sessionId}:${c.sourcePath}`;

interface SessionCleanupDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

/**
 * AG-12: clean up sessions by app, age, size and project. *Preview* is a dry
 * run listing the exact files; the chosen sessions are moved to the trash
 * (pinned ones are never listed).
 */
export function SessionCleanupDialog({
  open,
  onOpenChange,
}: SessionCleanupDialogProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [providers, setProviders] = useState<Set<string>>(
    () => new Set(CLEANUP_PROVIDERS),
  );
  const [days, setDays] = useState("30");
  const [minMb, setMinMb] = useState("");
  const [project, setProject] = useState("");
  const [plan, setPlan] = useState<CleanupPlan | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);

  const toggleProvider = (id: string, on: boolean) => {
    setProviders((current) => {
      const next = new Set(current);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
    setPlan(null);
  };

  const preview = async () => {
    setBusy(true);
    try {
      const daysNum = Number.parseInt(days, 10);
      const mb = Number.parseFloat(minMb);
      const result = await sessionsApi.planCleanup({
        providers: Array.from(providers),
        olderThanDays: Number.isFinite(daysNum) ? daysNum : undefined,
        minSizeBytes:
          Number.isFinite(mb) && mb > 0
            ? Math.round(mb * 1024 * 1024)
            : undefined,
        project: project.trim() || undefined,
      });
      setPlan(result);
      setChosen(new Set(result.candidates.map(candidateKey)));
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    } finally {
      setBusy(false);
    }
  };

  const selected = plan?.candidates.filter((c) => chosen.has(candidateKey(c)));
  const selectedBytes = (selected ?? []).reduce((n, c) => n + c.sizeBytes, 0);

  const refresh = async () => {
    await queryClient.invalidateQueries({ queryKey: ["sessions"] });
    await queryClient.invalidateQueries({ queryKey: ["trash"] });
  };

  const run = async () => {
    if (!selected || selected.length === 0) return;
    setBusy(true);
    try {
      const result = await sessionsApi.runCleanup(
        selected.map(({ providerId, sessionId, sourcePath }) => ({
          providerId,
          sessionId,
          sourcePath,
        })),
      );
      await refresh();
      const ids = result.trashIds;
      toast.success(
        t("sessionManager.cleanup.done", {
          count: ids.length,
          size: formatBytes(result.movedBytes),
        }),
        {
          duration: UNDO_TOAST_DURATION,
          action:
            ids.length > 0
              ? {
                  label: t("common.undo"),
                  onClick: async () => {
                    await uxApi.restoreTrashItems(ids);
                    await refresh();
                    toast.success(t("trash.undoRestored"));
                  },
                }
              : undefined,
        },
      );
      if (result.failed.length > 0) {
        toast.error(
          t("sessionManager.cleanup.failed", { count: result.failed.length }),
          { description: result.failed[0][1] },
        );
      }
      setPlan(null);
      onOpenChange(false);
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>{t("sessionManager.cleanup.title")}</DialogTitle>
          <DialogDescription>
            {t("sessionManager.cleanup.description")}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-3 px-6">
          <div className="flex flex-wrap gap-3">
            {CLEANUP_PROVIDERS.map((id) => (
              <label key={id} className="flex items-center gap-1.5 text-sm">
                <Checkbox
                  checked={providers.has(id)}
                  onCheckedChange={(v) => toggleProvider(id, Boolean(v))}
                />
                {getProviderLabel(id, t)}
              </label>
            ))}
          </div>
          <div className="grid grid-cols-3 gap-3">
            <div className="space-y-1">
              <Label htmlFor="cleanup-days">
                {t("sessionManager.cleanup.olderThanDays")}
              </Label>
              <Input
                id="cleanup-days"
                type="number"
                min={0}
                value={days}
                onChange={(e) => setDays(e.target.value)}
              />
            </div>
            <div className="space-y-1">
              <Label htmlFor="cleanup-size">
                {t("sessionManager.cleanup.minSizeMb")}
              </Label>
              <Input
                id="cleanup-size"
                type="number"
                min={0}
                step="0.1"
                value={minMb}
                onChange={(e) => setMinMb(e.target.value)}
              />
            </div>
            <div className="space-y-1">
              <Label htmlFor="cleanup-project">
                {t("sessionManager.cleanup.project")}
              </Label>
              <Input
                id="cleanup-project"
                value={project}
                onChange={(e) => setProject(e.target.value)}
              />
            </div>
          </div>
          {plan && (
            <div className="space-y-2">
              <p className="text-sm" data-testid="cleanup-summary">
                {t("sessionManager.cleanup.summary", {
                  count: selected?.length ?? 0,
                  size: formatBytes(selectedBytes),
                })}
                {plan.skippedPinned > 0 &&
                  " · " +
                    t("sessionManager.cleanup.skippedPinned", {
                      count: plan.skippedPinned,
                    })}
              </p>
              <ul className="max-h-64 space-y-1 overflow-auto rounded border p-2 text-xs">
                {plan.candidates.length === 0 && (
                  <li className="text-muted-foreground">
                    {t("sessionManager.cleanup.none")}
                  </li>
                )}
                {plan.candidates.map((c) => {
                  const key = candidateKey(c);
                  return (
                    <li key={key} className="flex items-start gap-2">
                      <Checkbox
                        checked={chosen.has(key)}
                        aria-label={c.title ?? c.sessionId}
                        onCheckedChange={(v) =>
                          setChosen((current) => {
                            const next = new Set(current);
                            if (v) next.add(key);
                            else next.delete(key);
                            return next;
                          })
                        }
                      />
                      <div className="min-w-0 flex-1">
                        <div className="flex justify-between gap-2">
                          <span className="truncate font-medium">
                            {c.title ?? c.sessionId}
                          </span>
                          <span className="shrink-0 text-muted-foreground">
                            {formatBytes(c.sizeBytes)}
                            {c.lastActiveAt
                              ? " · " + formatTimestamp(c.lastActiveAt)
                              : ""}
                          </span>
                        </div>
                        {c.files.map((f) => (
                          <div
                            key={f}
                            className="truncate font-mono text-[10px] text-muted-foreground"
                            title={f}
                          >
                            {f}
                          </div>
                        ))}
                      </div>
                    </li>
                  );
                })}
              </ul>
            </div>
          )}
        </div>
        <DialogFooter>
          <Button
            variant="outline"
            onClick={() => void preview()}
            disabled={busy || providers.size === 0}
          >
            {t("sessionManager.cleanup.preview")}
          </Button>
          <Button
            variant="destructive"
            onClick={() => void run()}
            disabled={busy || !selected || selected.length === 0}
          >
            {t("sessionManager.cleanup.moveToTrash")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
