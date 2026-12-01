import { useState } from "react";
import { useTranslation } from "react-i18next";
import { FolderOpen } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { toast } from "@/lib/toast";
import { settingsApi } from "@/lib/api";
import { skillsApi, type InstalledSkill } from "@/lib/api/skills";
import type { AppId } from "@/lib/api/types";
import { APP_ICON_MAP } from "@/config/appConfig";

/** Apps with a project skills folder (`<project>/.claude/skills`, ...). */
const PROJECT_SKILL_APPS: AppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
];

interface SkillProjectDialogProps {
  skill: InstalledSkill;
  onClose: () => void;
}

/** EX-09: copy a skill into a repository's skills folder for one app. */
export function SkillProjectDialog({
  skill,
  onClose,
}: SkillProjectDialogProps) {
  const { t } = useTranslation();
  const [projectDir, setProjectDir] = useState("");
  const [app, setApp] = useState<AppId>("claude");
  const [overwrite, setOverwrite] = useState(false);
  const [busy, setBusy] = useState(false);

  const choose = async () => {
    const dir = await settingsApi.pickDirectory(projectDir || undefined);
    if (dir) setProjectDir(dir);
  };

  const install = async () => {
    setBusy(true);
    try {
      const path = await skillsApi.installToProject(
        skill.id,
        projectDir,
        app,
        overwrite,
      );
      toast.success(t("skills.project.installed", { path }));
      onClose();
    } catch (e) {
      toast.error(t("skills.project.failed"), { error: e });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(next) => !next && onClose()}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>
            {t("skills.project.title", { name: skill.name })}
          </DialogTitle>
          <DialogDescription>
            {t("skills.project.description")}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-3 px-6 py-4">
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
          <div className="flex flex-wrap gap-3" role="radiogroup">
            {PROJECT_SKILL_APPS.map((id) => (
              <label key={id} className="flex items-center gap-1.5 text-sm">
                <input
                  type="radio"
                  name="skill-project-app"
                  checked={app === id}
                  onChange={() => setApp(id)}
                />
                {APP_ICON_MAP[id].label}
              </label>
            ))}
          </div>
          <label className="flex items-center gap-2 text-sm">
            <Checkbox
              checked={overwrite}
              onCheckedChange={(on: boolean) => setOverwrite(on)}
            />
            {t("skills.project.overwrite")}
          </label>
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button onClick={install} disabled={!projectDir || busy}>
            {t("skills.project.install")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
