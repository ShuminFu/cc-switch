import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Puzzle, ShieldAlert, ShieldCheck } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { toast } from "@/lib/toast";
import {
  declarativeAppsKey,
  pluginsApi,
  pluginsKey,
  pluginUsageTemplatesKey,
  type PluginInfo,
} from "@/lib/api/declarativeApps";
import { CatalogPluginList } from "./CatalogPluginList";

/**
 * PL-05: declarative plugins. Disabled until enabled here; the files a
 * plugin may write are listed before it is turned on.
 */
export function PluginSettings() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: plugins } = useQuery({
    queryKey: pluginsKey,
    queryFn: () => pluginsApi.list(),
  });
  const { data: dir } = useQuery({
    queryKey: [...pluginsKey, "dir"],
    queryFn: () => pluginsApi.dir(),
  });

  const toggle = async (plugin: PluginInfo, enabled: boolean) => {
    try {
      const next = await pluginsApi.setEnabled(plugin.id, enabled);
      queryClient.setQueryData(pluginsKey, next);
      await queryClient.invalidateQueries({ queryKey: declarativeAppsKey });
      await queryClient.invalidateQueries({ queryKey: ["catalog"] });
      await queryClient.invalidateQueries({
        queryKey: pluginUsageTemplatesKey,
      });
    } catch (e) {
      toast.error(t("common.error"), { description: String(e) });
    }
  };

  return (
    <section className="space-y-2" data-setting-id="plugins">
      <div className="flex items-center gap-2">
        <Puzzle className="size-4 text-violet-500" />
        <h4 className="text-sm font-medium">
          {t("settings.extensions.plugins.title")}
        </h4>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.extensions.plugins.description")}
      </p>
      {dir && (
        <p className="text-xs text-muted-foreground">
          {t("settings.extensions.plugins.folder")} <code>{dir}</code>
        </p>
      )}
      {plugins?.length === 0 && (
        <p className="text-xs text-muted-foreground">
          {t("settings.extensions.plugins.empty")}
        </p>
      )}
      <ul className="space-y-2">
        {plugins?.map((p) => (
          <li
            key={p.file}
            className="rounded-lg border border-border-default p-3 text-xs"
          >
            <div className="flex items-center justify-between gap-2">
              <div>
                <span className="text-sm font-medium">{p.name}</span>
                {p.version && (
                  <span className="ml-1 text-muted-foreground">
                    v{p.version}
                  </span>
                )}
                {!p.error && (
                  <span
                    className={
                      p.signed
                        ? "ml-2 inline-flex items-center gap-0.5 text-emerald-600 dark:text-emerald-400"
                        : "ml-2 inline-flex items-center gap-0.5 text-muted-foreground"
                    }
                    title={t(
                      p.signed
                        ? "settings.extensions.plugins.signedHint"
                        : "settings.extensions.plugins.unsignedHint",
                    )}
                  >
                    {p.signed ? (
                      <ShieldCheck className="size-3" />
                    ) : (
                      <ShieldAlert className="size-3" />
                    )}
                    {t(
                      p.signed
                        ? "settings.extensions.plugins.signed"
                        : "settings.extensions.plugins.unsigned",
                    )}
                  </span>
                )}
              </div>
              <Switch
                aria-label={t("settings.extensions.plugins.enable", {
                  name: p.name,
                })}
                checked={p.enabled}
                disabled={!!p.error}
                onCheckedChange={(v) => void toggle(p, v)}
              />
            </div>
            {p.description && (
              <p className="text-muted-foreground">{p.description}</p>
            )}
            {p.error && (
              <p className="text-red-600 dark:text-red-400">
                {t("settings.extensions.plugins.invalid")} {p.error}
              </p>
            )}
            {p.declaredPaths.length > 0 && (
              <p className="text-muted-foreground">
                {t("settings.extensions.plugins.declaredPaths")}{" "}
                {p.declaredPaths.map((path) => (
                  <code key={path} className="mr-1">
                    {path}
                  </code>
                ))}
              </p>
            )}
            {p.usageScripts.length > 0 && (
              <p className="text-muted-foreground">
                {t("settings.extensions.plugins.usageScripts", {
                  names: p.usageScripts.join(", "),
                })}
              </p>
            )}
            {p.presetApps.length > 0 && (
              <p className="text-muted-foreground">
                {t("settings.extensions.plugins.presetsFor", {
                  apps: p.presetApps.join(", "),
                })}
              </p>
            )}
          </li>
        ))}
      </ul>
      <CatalogPluginList />
    </section>
  );
}
