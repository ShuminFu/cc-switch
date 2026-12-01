import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Download, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { toast } from "@/lib/toast";
import { getErrorCode } from "@/lib/tauri";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  declarativeAppsKey,
  pluginsApi,
  pluginsKey,
  type CatalogPluginInfo,
} from "@/lib/api/declarativeApps";

const catalogPluginsKey = ["plugins", "catalog"] as const;

/**
 * CA-19: plugins offered by the signed catalog. Downloads are verified with
 * the release key before they reach the plugins folder; installed plugins
 * stay disabled until enabled above.
 */
export function CatalogPluginList() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [busy, setBusy] = useState<string | null>(null);
  const { data: entries } = useQuery({
    queryKey: catalogPluginsKey,
    queryFn: () => pluginsApi.catalog(),
  });

  const run = async (entry: CatalogPluginInfo, remove: boolean) => {
    setBusy(entry.id);
    try {
      const next = remove
        ? await pluginsApi.removeCatalogPlugin(entry.id)
        : await pluginsApi.installFromCatalog(entry.id);
      queryClient.setQueryData(pluginsKey, next);
      await queryClient.invalidateQueries({ queryKey: catalogPluginsKey });
      await queryClient.invalidateQueries({ queryKey: declarativeAppsKey });
      toast.success(
        t(
          remove
            ? "settings.extensions.plugins.catalog.removed"
            : "settings.extensions.plugins.catalog.installed",
          { name: entry.name },
        ),
      );
    } catch (e) {
      const description =
        getErrorCode(e) === "plugin.signature_invalid"
          ? t("settings.extensions.plugins.catalog.signatureInvalid")
          : extractErrorMessage(e);
      toast.error(t("common.error"), { description });
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="space-y-2 pt-2" data-setting-id="plugins-catalog">
      <h5 className="text-xs font-medium">
        {t("settings.extensions.plugins.catalog.title")}
      </h5>
      <p className="text-xs text-muted-foreground">
        {t("settings.extensions.plugins.catalog.description")}
      </p>
      {entries?.length === 0 && (
        <p className="text-xs text-muted-foreground">
          {t("settings.extensions.plugins.catalog.empty")}
        </p>
      )}
      <ul className="space-y-2">
        {entries?.map((entry) => {
          const installed = entry.installedVersion !== null;
          const outdated =
            installed && entry.installedVersion !== entry.version;
          return (
            <li
              key={entry.id}
              className="flex items-center justify-between gap-2 rounded-lg border border-border-default p-3 text-xs"
            >
              <div className="min-w-0">
                <span className="text-sm font-medium">{entry.name}</span>
                <span className="ml-1 text-muted-foreground">
                  v{entry.version}
                </span>
                {entry.description && (
                  <p className="text-muted-foreground">{entry.description}</p>
                )}
              </div>
              <div className="flex shrink-0 gap-1">
                {(!installed || outdated) && (
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={busy !== null}
                    onClick={() => void run(entry, false)}
                  >
                    <Download className="mr-1 size-3.5" />
                    {t(
                      outdated
                        ? "settings.extensions.plugins.catalog.update"
                        : "settings.extensions.plugins.catalog.install",
                    )}
                  </Button>
                )}
                {installed && (
                  <Button
                    size="icon"
                    variant="ghost"
                    className="h-8 w-8"
                    disabled={busy !== null}
                    onClick={() => void run(entry, true)}
                    aria-label={t(
                      "settings.extensions.plugins.catalog.remove",
                      {
                        name: entry.name,
                      },
                    )}
                  >
                    <Trash2 className="size-3.5" />
                  </Button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
