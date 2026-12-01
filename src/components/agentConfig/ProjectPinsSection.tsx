import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { FolderOpen, Pin, PinOff } from "lucide-react";
import { Button } from "@/components/ui/button";
import { providersApi, settingsApi, type AppId } from "@/lib/api";
import { projectPinsApi, type ProjectPin } from "@/lib/api/projectPins";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

const PIN_APPS: { app: AppId; label: string }[] = [
  { app: "claude", label: "Claude Code" },
  { app: "codex", label: "Codex" },
  { app: "gemini", label: "Gemini CLI" },
];

type ProviderOption = { id: string; name: string };

/**
 * AG-01: pin a provider for one project. The global config is not
 * switched; CC Switch writes project-local files (or a routing rule when
 * the proxy runs) and removes exactly what it added on unpin.
 */
export function ProjectPinsSection() {
  const { t } = useTranslation();
  const [project, setProject] = useState<string | null>(null);
  const [pins, setPins] = useState<ProjectPin[]>([]);
  const [providers, setProviders] = useState<Record<string, ProviderOption[]>>(
    {},
  );
  const [choice, setChoice] = useState<Record<string, string>>({});

  useEffect(() => {
    void (async () => {
      const next: Record<string, ProviderOption[]> = {};
      for (const { app } of PIN_APPS) {
        try {
          const map = (await providersApi.getAll(app)) ?? {};
          next[app] = Object.values(map).map((p) => ({
            id: p.id,
            name: p.name,
          }));
        } catch {
          next[app] = [];
        }
      }
      setProviders(next);
    })();
  }, []);

  const reload = useCallback(async (dir: string) => {
    try {
      setPins((await projectPinsApi.list(dir)) ?? []);
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    }
  }, []);

  const pickProject = async () => {
    const dir = await settingsApi.pickDirectory(project ?? undefined);
    if (!dir) return;
    setProject(dir);
    await reload(dir);
  };

  const pin = async (app: AppId) => {
    const providerId = choice[app] ?? providers[app]?.[0]?.id;
    if (!project || !providerId) return;
    try {
      const out = await projectPinsApi.pin(project, app, providerId);
      toast.success(t(`agentConfig.pins.mode.${out.mode}`), {
        description: out.hint ?? out.files.join("\n"),
      });
      for (const warning of out.warnings) toast.warning(warning);
      await reload(project);
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    }
  };

  const unpin = async (app: AppId) => {
    if (!project) return;
    try {
      await projectPinsApi.unpin(project, app);
      toast.success(t("agentConfig.pins.unpinned"));
      await reload(project);
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    }
  };

  return (
    <section
      aria-labelledby="agent-project-pins"
      className="rounded-xl border border-border bg-muted/30 p-4"
    >
      <div className="mb-1 flex items-center justify-between gap-2">
        <h2 id="agent-project-pins" className="font-medium">
          {t("agentConfig.pins.title")}
        </h2>
        <Button
          size="sm"
          variant="outline"
          className="h-7 gap-1 text-xs"
          onClick={() => void pickProject()}
        >
          <FolderOpen className="size-3" />
          {t("agentConfig.pins.chooseProject")}
        </Button>
      </div>
      <p className="mb-3 text-xs text-muted-foreground">
        {t("agentConfig.pins.description")}
      </p>
      {project && (
        <div className="space-y-2">
          <code className="block truncate text-xs">{project}</code>
          {PIN_APPS.map(({ app, label }) => {
            const current = pins.find((p) => p.app === app);
            const options = providers[app] ?? [];
            return (
              <div
                key={app}
                className="flex flex-wrap items-center gap-2 rounded-lg border border-border bg-background/60 p-2 text-sm"
              >
                <span className="w-28 shrink-0 font-medium">{label}</span>
                {current ? (
                  <span className="flex-1 truncate">
                    {current.provider}
                    {current.mode && (
                      <span className="ml-2 text-xs text-muted-foreground">
                        {t(`agentConfig.pins.mode.${current.mode}`)}
                      </span>
                    )}
                  </span>
                ) : (
                  <select
                    aria-label={t("agentConfig.pins.provider", { app: label })}
                    className="h-8 flex-1 rounded-md border border-input bg-background px-2 text-sm"
                    value={choice[app] ?? options[0]?.id ?? ""}
                    onChange={(e) =>
                      setChoice((c) => ({ ...c, [app]: e.target.value }))
                    }
                  >
                    {options.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                      </option>
                    ))}
                  </select>
                )}
                {current ? (
                  <Button
                    size="sm"
                    variant="ghost"
                    className="h-7 gap-1 text-xs"
                    onClick={() => void unpin(app)}
                  >
                    <PinOff className="size-3" />
                    {t("agentConfig.pins.unpin")}
                  </Button>
                ) : (
                  <Button
                    size="sm"
                    className="h-7 gap-1 text-xs"
                    disabled={options.length === 0}
                    onClick={() => void pin(app)}
                  >
                    <Pin className="size-3" />
                    {t("agentConfig.pins.pin")}
                  </Button>
                )}
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
