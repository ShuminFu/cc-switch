import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Loader2, RotateCcw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { liveConfigApi, type ActivityEntry } from "@/lib/api/liveConfig";
import { extractErrorMessage } from "@/utils/errorUtils";
import { fileName } from "./DiffView";
import { queryKeys } from "@/lib/query/keys";

export const activityLogKey = queryKeys.liveConfigActivity;

/**
 * UX-F7: timeline of config-changing actions with "restore to before this".
 * Reverts go through the backend's normal write paths; a file revert that
 * would overwrite later changes asks again before forcing.
 */
export function ActivityLogPanel() {
  const { t, i18n } = useTranslation();
  const queryClient = useQueryClient();
  const [target, setTarget] = useState<ActivityEntry | null>(null);
  const [conflict, setConflict] = useState<{
    entry: ActivityEntry;
    files: string[];
  } | null>(null);

  const { data: entries = [], isLoading } = useQuery({
    queryKey: activityLogKey,
    queryFn: () => liveConfigApi.listActivity(100),
    refetchOnWindowFocus: "always",
  });

  const refresh = () =>
    Promise.all([
      queryClient.invalidateQueries({ queryKey: queryKeys.liveConfigAll }),
      queryClient.invalidateQueries({ queryKey: queryKeys.providersAll }),
    ]);

  const revert = async (entry: ActivityEntry, force: boolean) => {
    try {
      const outcome = await liveConfigApi.revertActivity(entry.id, force);
      if (outcome.status === "conflict") {
        setConflict({ entry, files: outcome.conflicts });
        return;
      }
      if (outcome.skipped.length > 0) {
        toast.warning(
          t("liveConfig.activity.revertedPartially", {
            files: outcome.skipped.map(fileName).join(", "),
          }),
        );
      } else {
        toast.success(t("liveConfig.activity.reverted"));
      }
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      await refresh();
    }
  };

  const describe = (entry: ActivityEntry) => {
    const action = t(`liveConfig.activity.actions.${entry.action}`, {
      defaultValue: entry.action,
    });
    const app = entry.app
      ? t(`apps.${entry.app}`, { defaultValue: entry.app })
      : "";
    return [app, action].filter(Boolean).join(" · ");
  };

  if (isLoading) return <Loader2 className="h-4 w-4 animate-spin" />;

  return (
    <div className="space-y-2">
      <p className="text-sm text-muted-foreground">
        {t("liveConfig.activity.description")}
      </p>
      {entries.length === 0 && (
        <p className="text-sm text-muted-foreground">
          {t("liveConfig.activity.empty")}
        </p>
      )}
      <ul className="divide-y divide-border rounded-lg border border-border">
        {entries.map((entry) => (
          <li
            key={entry.id}
            className="flex items-center justify-between gap-3 px-3 py-2 text-sm"
          >
            <div className="min-w-0">
              <p className="font-medium truncate">
                {describe(entry)}
                {entry.summary && (
                  <span className="ml-2 font-normal text-muted-foreground">
                    {entry.summary}
                  </span>
                )}
              </p>
              <p className="text-xs text-muted-foreground truncate">
                {new Date(entry.timestamp).toLocaleString(
                  i18n.language || undefined,
                )}
                {(entry.files?.length ?? 0) > 0 &&
                  ` · ${(entry.files ?? []).map((f) => fileName(f.path)).join(", ")}`}
                {entry.revertedAt &&
                  ` · ${t("liveConfig.activity.revertedTag")}`}
              </p>
            </div>
            {entry.revert && !entry.revertedAt && (
              <Button
                size="sm"
                variant="outline"
                onClick={() => setTarget(entry)}
                aria-label={t("liveConfig.activity.revert")}
              >
                <RotateCcw className="h-3.5 w-3.5 mr-1" />
                {t("liveConfig.activity.revert")}
              </Button>
            )}
          </li>
        ))}
      </ul>

      <ConfirmDialog
        isOpen={target !== null}
        title={t("liveConfig.activity.revertTitle")}
        message={t("liveConfig.activity.revertMessage", {
          action: target ? describe(target) : "",
        })}
        confirmText={t("liveConfig.activity.revert")}
        onConfirm={async () => {
          const entry = target;
          setTarget(null);
          if (entry) await revert(entry, false);
        }}
        onCancel={() => setTarget(null)}
      />
      <ConfirmDialog
        isOpen={conflict !== null}
        title={t("liveConfig.activity.conflictTitle")}
        message={t("liveConfig.activity.conflictMessage", {
          files: conflict ? conflict.files.map(fileName).join(", ") : "",
        })}
        confirmText={t("liveConfig.activity.revertAnyway")}
        onConfirm={async () => {
          const pending = conflict;
          setConflict(null);
          if (pending) await revert(pending.entry, true);
        }}
        onCancel={() => setConflict(null)}
      />
    </div>
  );
}
