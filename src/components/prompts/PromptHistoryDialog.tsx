import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { History, RotateCcw } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { diffLines, withContext } from "@/lib/lineDiff";
import { toast } from "@/lib/toast";
import {
  promptsApi,
  type AppId,
  type Prompt,
  type PromptVersion,
} from "@/lib/api";

interface PromptHistoryDialogProps {
  appId: AppId;
  prompt: Prompt;
  onClose: () => void;
  onRestored: () => void;
}

/** PL-14: saved versions of a prompt, a diff against the current text, restore. */
export function PromptHistoryDialog({
  appId,
  prompt,
  onClose,
  onRestored,
}: PromptHistoryDialogProps) {
  const { t, i18n } = useTranslation();
  const [versions, setVersions] = useState<PromptVersion[] | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [restoring, setRestoring] = useState(false);

  useEffect(() => {
    let cancelled = false;
    promptsApi
      .listVersions(appId, prompt.id)
      .then((list) => {
        if (cancelled) return;
        setVersions(list);
        // Preselect the newest version that differs from the current text.
        const firstOld = list.find((v) => v.content !== prompt.content);
        setSelectedId((firstOld ?? list[0])?.id ?? null);
      })
      .catch(() => {
        if (!cancelled) setVersions([]);
        toast.error(t("prompts.history.loadFailed"));
      });
    return () => {
      cancelled = true;
    };
  }, [appId, prompt.id, prompt.content, t]);

  const selected = versions?.find((v) => v.id === selectedId) ?? null;
  const rows = useMemo(
    () =>
      selected ? withContext(diffLines(prompt.content, selected.content)) : [],
    [prompt.content, selected],
  );
  const unchanged = selected !== null && selected.content === prompt.content;

  const restore = async () => {
    if (!selected) return;
    setRestoring(true);
    try {
      await promptsApi.restoreVersion(appId, prompt.id, selected.id);
      toast.success(t("prompts.history.restored"), { closeButton: true });
      onRestored();
      onClose();
    } catch {
      toast.error(t("prompts.history.restoreFailed"));
    } finally {
      setRestoring(false);
    }
  };

  const formatTime = (ms: number) =>
    new Date(ms).toLocaleString(i18n.language, {
      dateStyle: "medium",
      timeStyle: "short",
    });

  return (
    <Dialog open onOpenChange={(next) => !next && onClose()}>
      <DialogContent className="max-w-4xl">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <History size={18} />
            {t("prompts.history.title", { name: prompt.name })}
          </DialogTitle>
          <DialogDescription>
            {t("prompts.history.description")}
          </DialogDescription>
        </DialogHeader>
        <div className="grid max-h-[60vh] grid-cols-[14rem_1fr] gap-3 overflow-hidden px-6 py-4">
          <ul
            className="space-y-1 overflow-y-auto"
            aria-label={t("prompts.history.versions")}
          >
            {versions?.length === 0 && (
              <li className="text-sm text-muted-foreground">
                {t("prompts.history.empty")}
              </li>
            )}
            {versions?.map((v) => (
              <li key={v.id}>
                <button
                  type="button"
                  onClick={() => setSelectedId(v.id)}
                  aria-pressed={v.id === selectedId}
                  className={cn(
                    "w-full rounded-md px-2 py-1.5 text-left text-xs hover:bg-muted",
                    v.id === selectedId && "bg-muted font-medium",
                  )}
                >
                  <div>{formatTime(v.createdAt)}</div>
                  <div className="text-muted-foreground">
                    {t(`prompts.history.source.${v.source}`)}
                    {v.name !== prompt.name ? ` · ${v.name}` : ""}
                  </div>
                </button>
              </li>
            ))}
          </ul>
          <pre
            className="overflow-auto rounded-lg border border-border p-2 text-[11px] leading-5"
            aria-label={t("prompts.history.diff")}
          >
            {unchanged && (
              <div className="text-muted-foreground">
                {t("prompts.history.sameAsCurrent")}
              </div>
            )}
            {!unchanged &&
              rows.map((row, idx) =>
                row.type === "skip" ? (
                  <div key={idx} className="text-muted-foreground">
                    {t("ux.review.unchangedLines", { count: row.count })}
                  </div>
                ) : (
                  <div
                    key={idx}
                    className={cn(
                      row.type === "add" &&
                        "bg-emerald-500/15 text-emerald-800 dark:text-emerald-300",
                      row.type === "del" &&
                        "bg-red-500/15 text-red-800 dark:text-red-300",
                    )}
                  >
                    <span aria-hidden="true">
                      {row.type === "add"
                        ? "+ "
                        : row.type === "del"
                          ? "- "
                          : "  "}
                    </span>
                    <span className="sr-only">
                      {row.type === "add"
                        ? t("ux.review.added")
                        : row.type === "del"
                          ? t("ux.review.removed")
                          : ""}
                    </span>
                    {row.text}
                  </div>
                ),
              )}
          </pre>
        </div>
        <DialogFooter>
          <p className="mr-auto self-center text-xs text-muted-foreground">
            {t("prompts.history.diffLegend")}
          </p>
          <Button variant="outline" onClick={onClose}>
            {t("common.close")}
          </Button>
          <Button
            onClick={restore}
            disabled={!selected || unchanged || restoring}
          >
            <RotateCcw size={14} className="mr-1" />
            {t("prompts.history.restore")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
