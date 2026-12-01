import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Loader2 } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { skillsApi, type SkillChangelog } from "@/lib/api/skills";
import {
  useSetSkillPin,
  type InstalledSkill,
  type SkillUpdateInfo,
} from "@/hooks/useSkills";
import { formatSkillError } from "@/lib/errors/skillErrorParser";

interface Props {
  skill: InstalledSkill;
  update?: SkillUpdateInfo;
  onClose: () => void;
}

const short = (sha?: string | null) => (sha ? sha.slice(0, 7) : null);

/**
 * Version details of an installed skill (SKILL-F1): installed commit, pin to a
 * tag / SHA or unpin, changed files of a pending update and the commit log.
 */
export function SkillVersionDialog({ skill, update, onClose }: Props) {
  const { t } = useTranslation();
  const [pinRef, setPinRef] = useState(skill.pinnedRef ?? "");
  const [changelog, setChangelog] = useState<SkillChangelog | null>(null);
  const [loadingLog, setLoadingLog] = useState(false);
  const pinMutation = useSetSkillPin();
  const fromRepo = !!(skill.repoOwner && skill.repoName);

  const applyPin = async (gitRef: string | null) => {
    try {
      const updated = await pinMutation.mutateAsync({ id: skill.id, gitRef });
      toast.success(
        gitRef
          ? t("skills.version.pinned", { ref: gitRef })
          : t("skills.version.unpinned"),
        { closeButton: true },
      );
      setPinRef(updated.pinnedRef ?? "");
    } catch (error) {
      const { title, description } = formatSkillError(
        String(error),
        t,
        "skills.version.pinFailed",
      );
      toast.error(title, { description, duration: 8000 });
    }
  };

  const loadChangelog = async () => {
    setLoadingLog(true);
    try {
      setChangelog(await skillsApi.getChangelog(skill.id));
    } catch (error) {
      const { title, description } = formatSkillError(
        String(error),
        t,
        "skills.version.changelogFailed",
      );
      toast.error(title, { description, duration: 8000 });
    } finally {
      setLoadingLog(false);
    }
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle>
            {t("skills.version.title", { name: skill.name })}
          </DialogTitle>
          <DialogDescription>
            {fromRepo
              ? `${skill.repoOwner}/${skill.repoName}`
              : t("skills.local")}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-4 px-6 pb-6 text-sm">
          <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
            <dt className="text-muted-foreground">
              {t("skills.version.branch")}
            </dt>
            <dd className="font-mono">{skill.repoBranch ?? "—"}</dd>
            <dt className="text-muted-foreground">
              {t("skills.version.commit")}
            </dt>
            <dd className="font-mono" data-testid="skill-commit">
              {short(skill.commitSha) ?? t("skills.version.unknown")}
            </dd>
            <dt className="text-muted-foreground">
              {t("skills.version.pinnedTo")}
            </dt>
            <dd className="font-mono">
              {skill.pinnedRef ?? t("skills.version.notPinned")}
            </dd>
          </dl>

          {fromRepo && (
            <div className="space-y-2">
              <label className="block text-xs text-muted-foreground">
                {t("skills.version.pinHint")}
              </label>
              <div className="flex gap-2">
                <Input
                  value={pinRef}
                  onChange={(e) => setPinRef(e.target.value)}
                  placeholder={t("skills.version.pinPlaceholder")}
                  aria-label={t("skills.version.pinPlaceholder")}
                />
                <Button
                  onClick={() => applyPin(pinRef.trim())}
                  disabled={!pinRef.trim() || pinMutation.isPending}
                >
                  {pinMutation.isPending && (
                    <Loader2 className="w-4 h-4 mr-1 animate-spin" />
                  )}
                  {t("skills.version.pin")}
                </Button>
                {skill.pinnedRef && (
                  <Button
                    variant="outline"
                    onClick={() => applyPin(null)}
                    disabled={pinMutation.isPending}
                  >
                    {t("skills.version.unpin")}
                  </Button>
                )}
              </div>
            </div>
          )}

          {update && (
            <div>
              <div className="font-medium">
                {t("skills.version.pendingUpdate", {
                  from: short(update.currentCommit) ?? "?",
                  to: short(update.remoteCommit) ?? "?",
                })}
              </div>
              {(update.changedFiles?.length ?? 0) > 0 && (
                <ul
                  className="mt-1 max-h-40 overflow-y-auto font-mono text-xs"
                  data-testid="skill-changed-files"
                >
                  {update.changedFiles?.map((f) => (
                    <li key={f.path}>
                      <span
                        className={
                          f.change === "added"
                            ? "text-emerald-600"
                            : f.change === "removed"
                              ? "text-red-600"
                              : "text-amber-600"
                        }
                      >
                        {f.change === "added"
                          ? "+"
                          : f.change === "removed"
                            ? "−"
                            : "~"}
                      </span>{" "}
                      {f.path}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}

          {fromRepo && (
            <div>
              <Button
                variant="outline"
                size="sm"
                onClick={loadChangelog}
                disabled={loadingLog}
              >
                {loadingLog && (
                  <Loader2 className="w-4 h-4 mr-1 animate-spin" />
                )}
                {t("skills.version.loadChangelog")}
              </Button>
              {changelog && (
                <div className="mt-2 space-y-1">
                  {changelog.commits.length === 0 ? (
                    <div className="text-muted-foreground">
                      {t("skills.version.noNewCommits")}
                    </div>
                  ) : (
                    <ul className="max-h-48 overflow-y-auto text-xs space-y-1">
                      {changelog.commits.map((c) => (
                        <li key={c.sha}>
                          <span className="font-mono text-muted-foreground">
                            {short(c.sha)}
                          </span>{" "}
                          {c.message}
                          {c.author ? (
                            <span className="text-muted-foreground">
                              {" "}
                              — {c.author}
                            </span>
                          ) : null}
                        </li>
                      ))}
                    </ul>
                  )}
                  {changelog.truncated && changelog.commits.length > 0 && (
                    <div className="text-xs text-muted-foreground">
                      {t("skills.version.changelogTruncated")}
                    </div>
                  )}
                  {changelog.rateLimitRemaining != null && (
                    <div className="text-xs text-muted-foreground">
                      {t("skills.version.rateLimit", {
                        count: changelog.rateLimitRemaining,
                      })}
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
