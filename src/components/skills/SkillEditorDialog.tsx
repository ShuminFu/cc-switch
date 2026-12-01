import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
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
import { toast } from "@/lib/toast";
import { skillsApi } from "@/lib/api/skills";
import type { AppId } from "@/lib/api/types";
import type { SkillMdCheck } from "@/types/generated/SkillMdCheck";
import { APP_ICON_MAP, SKILLS_APP_IDS } from "@/config/appConfig";

const TEMPLATE = `---
name: my-skill
description: What this skill does and when to use it.
---

# My skill

Instructions for the agent.
`;

interface SkillEditorDialogProps {
  /** Installed skill to edit; `null` creates a new one. */
  skillId: string | null;
  currentApp: AppId;
  onClose: () => void;
}

/**
 * EX-09: create or edit a skill's SKILL.md. The front matter is checked as
 * you type (name / description rules); a new skill is enabled for the
 * selected apps and synced to their skill folders.
 */
export function SkillEditorDialog({
  skillId,
  currentApp,
  onClose,
}: SkillEditorDialogProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [content, setContent] = useState(skillId ? "" : TEMPLATE);
  const [loaded, setLoaded] = useState(!skillId);
  const [check, setCheck] = useState<SkillMdCheck | null>(null);
  const [apps, setApps] = useState<AppId[]>(
    SKILLS_APP_IDS.includes(currentApp) ? [currentApp] : ["claude"],
  );
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!skillId) return;
    skillsApi
      .getSkillContent(skillId)
      .then((text) => {
        setContent(text);
        setLoaded(true);
      })
      .catch((e) => toast.error(t("skills.editor.loadFailed"), { error: e }));
  }, [skillId, t]);

  useEffect(() => {
    if (!loaded) return;
    const timer = setTimeout(() => {
      skillsApi
        .validateSkillMd(content)
        .then(setCheck)
        .catch(() => setCheck(null));
    }, 250);
    return () => clearTimeout(timer);
  }, [content, loaded]);

  const save = async () => {
    setSaving(true);
    try {
      if (skillId) {
        await skillsApi.updateSkillContent(skillId, content);
      } else {
        await skillsApi.createSkill(content, apps);
      }
      await queryClient.invalidateQueries({
        queryKey: ["skills", "installed"],
      });
      toast.success(t("skills.editor.saved"));
      onClose();
    } catch (e) {
      toast.error(t("skills.editor.saveFailed"), { error: e });
    } finally {
      setSaving(false);
    }
  };

  const valid = check !== null && check.errors.length === 0;

  return (
    <Dialog open onOpenChange={(next) => !next && onClose()}>
      <DialogContent className="max-w-3xl">
        <DialogHeader>
          <DialogTitle>
            {skillId ? t("skills.editor.editTitle") : t("skills.editor.title")}
          </DialogTitle>
          <DialogDescription>
            {t("skills.editor.description")}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-3 px-6 py-4">
          <textarea
            className="h-[45vh] w-full rounded-md border border-border-default bg-background p-3 font-mono text-xs"
            value={content}
            onChange={(e) => setContent(e.target.value)}
            spellCheck={false}
            aria-label={t("skills.editor.content")}
            disabled={!loaded}
          />
          {check && check.errors.length > 0 && (
            <ul
              className="space-y-0.5 text-xs text-destructive"
              data-testid="skill-editor-errors"
            >
              {check.errors.map((code) => (
                <li key={code}>{t(`skills.editor.errors.${code}`)}</li>
              ))}
            </ul>
          )}
          {!skillId && (
            <div className="flex flex-wrap gap-4">
              <span className="text-sm">{t("skills.editor.enableFor")}</span>
              {SKILLS_APP_IDS.map((app) => (
                <label key={app} className="flex items-center gap-2 text-sm">
                  <Checkbox
                    checked={apps.includes(app)}
                    onCheckedChange={(on: boolean) =>
                      setApps((prev) =>
                        on ? [...prev, app] : prev.filter((a) => a !== app),
                      )
                    }
                  />
                  {APP_ICON_MAP[app].label}
                </label>
              ))}
            </div>
          )}
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button onClick={save} disabled={!valid || saving}>
            {t("common.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
