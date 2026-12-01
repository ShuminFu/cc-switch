/**
 * Switch history timeline with per-file diff and one-click revert (CCS-715).
 * Each entry shows what caused it (CCS-1016); entries of one operation
 * (a profile apply, an import) can be undone together (CCS-1304). Entries
 * written by a newer version are listed read-only.
 */
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  ChevronDown,
  ChevronRight,
  Layers,
  RotateCcw,
  Undo2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { UnifiedDiffView } from "@/components/common/UnifiedDiffView";
import { RevealSecretsToggle } from "@/components/common/RevealSecretsToggle";
import { providersApi, type AppId } from "@/lib/api";
import type {
  SwitchHistoryEntry,
  SwitchRevertResult,
  SwitchRevertTarget,
} from "@/lib/api/providers";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";

const APPS: AppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

interface SwitchHistoryTimelineProps {
  retain?: number;
  onRetainChange: (retain: number) => void;
}

function EntryDiff({ id }: { id: string }) {
  const { t } = useTranslation();
  // CCS-907: keys are masked unless the user reveals them.
  const [reveal, setReveal] = useState(false);
  const diff = useQuery({
    queryKey: queryKeys.switchHistory.diff(id, reveal),
    queryFn: () => providersApi.getSwitchHistoryDiff(id, reveal),
  });
  if (diff.isLoading) {
    return (
      <p className="text-xs text-muted-foreground">
        {t("switchHistory.loadingDiff")}
      </p>
    );
  }
  if (diff.error) {
    return (
      <p className="text-xs text-destructive">
        {extractErrorMessage(diff.error)}
      </p>
    );
  }
  return (
    <div className="space-y-2">
      <div className="flex justify-end">
        <RevealSecretsToggle revealed={reveal} onChange={setReveal} />
      </div>
      {(diff.data ?? []).map((file) => (
        <div key={file.path} className="space-y-1">
          <p className="break-all font-mono text-xs">{file.path}</p>
          {file.diff ? (
            <UnifiedDiffView diff={file.diff} />
          ) : (
            <p className="text-xs text-muted-foreground">
              {t("switchHistory.noTextDiff")}
            </p>
          )}
        </div>
      ))}
    </div>
  );
}

export function SwitchHistoryTimeline({
  retain,
  onRetainChange,
}: SwitchHistoryTimelineProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [app, setApp] = useState<AppId | "all">("all");
  const [expanded, setExpanded] = useState<string | null>(null);
  const [pending, setPending] = useState<{
    entry: SwitchHistoryEntry;
    target: SwitchRevertTarget;
    /** Revert every entry of the entry's group. */
    group: boolean;
  } | null>(null);
  const [retainDraft, setRetainDraft] = useState(String(retain ?? 50));

  const history = useQuery({
    queryKey: queryKeys.switchHistory.list(app),
    queryFn: () =>
      providersApi.listSwitchHistory(app === "all" ? undefined : app),
  });

  const revert = useAppMutation({
    mutationFn: ({
      entry,
      target,
      group,
    }: {
      entry: SwitchHistoryEntry;
      target: SwitchRevertTarget;
      group: boolean;
    }): Promise<SwitchRevertResult> =>
      group && entry.groupId
        ? providersApi.revertSwitchHistoryGroup(entry.groupId, target)
        : providersApi.revertSwitchHistory(entry.id, target),
    onSuccess: async (result) => {
      if (result.byteIdentical) {
        toast.success(t("switchHistory.reverted"));
      } else {
        // The files changed after the entry: the provider of that point was
        // restored instead of the exact bytes (CCS-1015).
        toast.warning(t("switchHistory.providerRestored"));
      }
      await queryClient.invalidateQueries({
        queryKey: queryKeys.switchHistory.all,
      });
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers.all,
      });
    },
    onError: (error) =>
      toast.error(
        t("switchHistory.revertFailed", { error: extractErrorMessage(error) }),
      ),
  });

  const name = (id?: string | null, label?: string | null) =>
    label || id || t("switchHistory.none");

  // Entries per group: the group action is offered when it spans several.
  const groupSizes = new Map<string, number>();
  for (const entry of history.data ?? []) {
    if (entry.groupId) {
      groupSizes.set(entry.groupId, (groupSizes.get(entry.groupId) ?? 0) + 1);
    }
  }

  return (
    <div className="space-y-3" data-settings-anchor="switchHistory">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="space-y-1">
          <Label>{t("settings.lifecycle.history")}</Label>
          <p className="text-xs text-muted-foreground">
            {t("settings.lifecycle.historyHint")}
          </p>
        </div>
        <div className="flex items-end gap-2">
          <div className="space-y-1">
            <Label htmlFor="switch-history-retain" className="text-xs">
              {t("switchHistory.retain")}
            </Label>
            <Input
              id="switch-history-retain"
              type="number"
              min={1}
              max={1000}
              className="h-9 w-24"
              value={retainDraft}
              onChange={(e) => setRetainDraft(e.target.value)}
              onBlur={() => {
                const value = Math.min(
                  1000,
                  Math.max(1, Number.parseInt(retainDraft, 10) || 50),
                );
                setRetainDraft(String(value));
                if (value !== retain) onRetainChange(value);
              }}
            />
          </div>
          <Select
            value={app}
            onValueChange={(value) => setApp(value as AppId | "all")}
          >
            <SelectTrigger
              className="h-9 w-36"
              aria-label={t("switchHistory.app")}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">{t("switchHistory.allApps")}</SelectItem>
              {APPS.map((id) => (
                <SelectItem key={id} value={id}>
                  {t(`apps.${id}`)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      </div>

      {history.data?.length === 0 && (
        <p className="text-sm text-muted-foreground">
          {t("switchHistory.empty")}
        </p>
      )}
      <ol className="space-y-2">
        {(history.data ?? []).map((entry) => {
          const open = expanded === entry.id;
          return (
            <li
              key={entry.id}
              className="rounded-lg border border-border p-3 text-sm"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <button
                  type="button"
                  className="flex min-w-0 items-center gap-2 text-left"
                  onClick={() => setExpanded(open ? null : entry.id)}
                  aria-expanded={open}
                >
                  {open ? (
                    <ChevronDown className="h-4 w-4 shrink-0" />
                  ) : (
                    <ChevronRight className="h-4 w-4 shrink-0" />
                  )}
                  <span className="text-muted-foreground">
                    {new Date(entry.at).toLocaleString()}
                  </span>
                  <span className="rounded bg-muted px-1.5 py-0.5 text-xs">
                    {t(`apps.${entry.app}`)}
                  </span>
                  {entry.source && entry.source !== "unknown" && (
                    <span className="rounded border border-border px-1.5 py-0.5 text-xs text-muted-foreground">
                      {t(`switchHistory.source.${entry.source}`)}
                    </span>
                  )}
                  {entry.groupId &&
                    (groupSizes.get(entry.groupId) ?? 0) > 1 && (
                      <span
                        className="flex items-center gap-1 text-xs text-muted-foreground"
                        title={t("switchHistory.groupHint")}
                      >
                        <Layers className="h-3.5 w-3.5" />
                        {t("switchHistory.groupCount", {
                          count: groupSizes.get(entry.groupId) ?? 0,
                        })}
                      </span>
                    )}
                  <span className="truncate">
                    {t(
                      entry.kind === "revert"
                        ? "switchHistory.revertSummary"
                        : "switchHistory.switchSummary",
                      {
                        from: name(entry.fromId, entry.fromName),
                        to: name(entry.toId, entry.toName),
                      },
                    )}
                  </span>
                </button>
                {entry.kind === "unknown" ? (
                  <span className="text-xs text-muted-foreground">
                    {t("switchHistory.readOnly")}
                  </span>
                ) : (
                  <div className="flex gap-1">
                    {entry.groupId &&
                      (groupSizes.get(entry.groupId) ?? 0) > 1 && (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={revert.isPending}
                          onClick={() =>
                            setPending({ entry, target: "before", group: true })
                          }
                        >
                          <Layers className="mr-1 h-3.5 w-3.5" />
                          {t("switchHistory.revertGroup")}
                        </Button>
                      )}
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={revert.isPending}
                      onClick={() =>
                        setPending({ entry, target: "after", group: false })
                      }
                    >
                      <RotateCcw className="mr-1 h-3.5 w-3.5" />
                      {t("switchHistory.revertAfter")}
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={revert.isPending}
                      onClick={() =>
                        setPending({ entry, target: "before", group: false })
                      }
                    >
                      <Undo2 className="mr-1 h-3.5 w-3.5" />
                      {t("switchHistory.revertBefore")}
                    </Button>
                  </div>
                )}
              </div>
              {open && (
                <div className="mt-3">
                  <EntryDiff id={entry.id} />
                </div>
              )}
            </li>
          );
        })}
      </ol>

      <ConfirmDialog
        isOpen={pending !== null}
        variant="info"
        title={t("switchHistory.confirmTitle")}
        message={
          pending?.group
            ? t("switchHistory.confirmGroup", {
                count: groupSizes.get(pending.entry.groupId ?? "") ?? 0,
              })
            : t(
                pending?.target === "before"
                  ? "switchHistory.confirmBefore"
                  : "switchHistory.confirmAfter",
                { count: pending?.entry.files.length ?? 0 },
              )
        }
        confirmText={t("switchHistory.confirm")}
        onConfirm={() => {
          if (pending) revert.mutate(pending);
          setPending(null);
        }}
        onCancel={() => setPending(null)}
      />
    </div>
  );
}
