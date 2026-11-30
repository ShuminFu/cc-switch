import { useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, Loader2 } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { skillsApi } from "@/lib/api";
import type { SkillFileDiff } from "@/lib/api/skills";
import { extractErrorMessage } from "@/utils/errorUtils";

interface SkillLocalChangesDialogProps {
  skillId: string;
  skillName: string;
  onOverwrite: () => void;
  onKeep: () => void;
}

function diffLineClass(line: string): string {
  if (line.startsWith("+++") || line.startsWith("---")) {
    return "text-muted-foreground";
  }
  if (line.startsWith("@@")) return "text-blue-600 dark:text-blue-400";
  if (line.startsWith("+")) {
    return "bg-green-500/10 text-green-700 dark:text-green-400";
  }
  if (line.startsWith("-")) {
    return "bg-red-500/10 text-red-700 dark:text-red-400";
  }
  return "";
}

/**
 * Asked when a skill update would overwrite local edits (CCS-412):
 * overwrite, keep the local version, or look at a read-only per-file unified
 * diff between the installed copy and the update first.
 */
export function SkillLocalChangesDialog({
  skillId,
  skillName,
  onOverwrite,
  onKeep,
}: SkillLocalChangesDialogProps) {
  const { t } = useTranslation();
  const [diffs, setDiffs] = useState<SkillFileDiff[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const loadDiff = async () => {
    setLoading(true);
    setError(null);
    try {
      setDiffs(await skillsApi.diffSkillUpdate(skillId));
    } catch (err) {
      setError(extractErrorMessage(err));
    } finally {
      setLoading(false);
    }
  };

  const changeLabel = (change: SkillFileDiff["change"]) =>
    t(`skills.localChangesDiff.change.${change}`);

  return (
    <Dialog open onOpenChange={(open) => !open && onKeep()}>
      <DialogContent className={diffs ? "max-w-3xl" : "max-w-md"} zIndex="top">
        <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
          <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
            <AlertTriangle className="h-5 w-5 text-destructive" />
            {t("skills.localChangesTitle")}
          </DialogTitle>
          <DialogDescription className="whitespace-pre-line text-sm leading-relaxed">
            {t("skills.localChangesMessage", { name: skillName })}
          </DialogDescription>
        </DialogHeader>

        {(diffs || error) && (
          <div
            className="max-h-[50vh] space-y-3 overflow-auto px-6 pt-3"
            data-testid="skill-diff"
          >
            {error && <p className="text-sm text-destructive">{error}</p>}
            {diffs && diffs.length === 0 && (
              <p className="text-sm text-muted-foreground">
                {t("skills.localChangesDiff.noDifferences")}
              </p>
            )}
            {diffs?.map((file) => (
              <div key={file.path} className="rounded-md border">
                <div className="flex items-center justify-between gap-2 border-b bg-muted/50 px-3 py-1.5 text-xs">
                  <span className="break-all font-mono">{file.path}</span>
                  <span className="shrink-0 text-muted-foreground">
                    {changeLabel(file.change)}
                  </span>
                </div>
                {file.diff ? (
                  <pre className="overflow-x-auto p-2 font-mono text-xs leading-relaxed">
                    {file.diff.split("\n").map((line, index) => (
                      <div key={index} className={diffLineClass(line)}>
                        {line || " "}
                      </div>
                    ))}
                  </pre>
                ) : (
                  <p className="px-3 py-2 text-xs text-muted-foreground">
                    {file.binary
                      ? t("skills.localChangesDiff.binary")
                      : t("skills.localChangesDiff.tooLarge")}
                  </p>
                )}
              </div>
            ))}
          </div>
        )}

        <DialogFooter className="flex flex-wrap gap-2 border-t-0 bg-transparent pt-4">
          <Button variant="outline" onClick={onKeep}>
            {t("skills.localChangesDiff.keep")}
          </Button>
          {!diffs && (
            <Button variant="outline" onClick={loadDiff} disabled={loading}>
              {loading && <Loader2 className="mr-1 h-4 w-4 animate-spin" />}
              {t("skills.localChangesDiff.showDiff")}
            </Button>
          )}
          <Button variant="destructive" onClick={onOverwrite}>
            {t("skills.overwriteLocalChanges")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
