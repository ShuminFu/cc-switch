import { useTranslation } from "react-i18next";
import { Checkbox } from "@/components/ui/checkbox";
import { useInstalledSkills } from "@/hooks/useSkills";
import {
  declarativeAppsApi,
  type DeclarativeAppInfo,
  type DeclarativeAppState,
} from "@/lib/api/declarativeApps";

interface DeclarativeExtrasProps {
  app: DeclarativeAppInfo;
  run: (
    action: () => Promise<DeclarativeAppState>,
    successKey: string,
  ) => Promise<void>;
}

/**
 * CA-21: the prompt file and skills folder a declarative app declares.
 * Prompts are shared with the app from the Prompts page; skills are picked
 * here and synced into the app's skills folder.
 */
export function DeclarativeExtras({ app, run }: DeclarativeExtrasProps) {
  const { t } = useTranslation();
  const { spec, state } = app;
  const { data: skills } = useInstalledSkills();

  const toggleSkill = (directory: string, on: boolean) => {
    const next = on
      ? [...state.skills, directory]
      : state.skills.filter((d) => d !== directory);
    void run(
      () => declarativeAppsApi.setSkills(spec.id, next),
      "moreApps.skills.synced",
    );
  };

  return (
    <>
      {spec.promptFile && (
        <div>
          <h4 className="mb-1 text-sm font-medium">
            {t("moreApps.prompts.title")}
          </h4>
          <p className="text-xs text-muted-foreground">
            {t("moreApps.prompts.description", { file: spec.promptFile })}
          </p>
        </div>
      )}
      {spec.skillsDir && (
        <div>
          <h4 className="mb-1 text-sm font-medium">
            {t("moreApps.skills.title")}
          </h4>
          <p className="mb-2 text-xs text-muted-foreground">
            {t("moreApps.skills.description", { dir: spec.skillsDir })}
          </p>
          {!skills || skills.length === 0 ? (
            <p className="text-xs text-muted-foreground">
              {t("moreApps.skills.none")}
            </p>
          ) : (
            <div className="flex flex-wrap gap-x-4 gap-y-2">
              {skills.map((skill) => (
                <label
                  key={skill.id}
                  className="flex items-center gap-1.5 text-xs"
                >
                  <Checkbox
                    checked={state.skills.includes(skill.directory)}
                    onCheckedChange={(v) =>
                      toggleSkill(skill.directory, v === true)
                    }
                  />
                  {skill.name || skill.directory}
                </label>
              ))}
            </div>
          )}
        </div>
      )}
      {spec.sessions && (
        <p className="text-xs text-muted-foreground">
          {t("moreApps.sessions.description", { glob: spec.sessions.glob })}
        </p>
      )}
    </>
  );
}
