import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Switch } from "@/components/ui/switch";
import { agentConfigApi } from "@/lib/api";
import type { CodexProfileEntry } from "@/lib/api/agentConfig";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

/**
 * AG-04: expose Codex providers as `codex --profile cc-<slug>` without
 * changing the default provider.
 */
export function CodexProfilesSection() {
  const { t } = useTranslation();
  const [entries, setEntries] = useState<CodexProfileEntry[]>([]);

  const reload = useCallback(async () => {
    try {
      setEntries(await agentConfigApi.codexProfiles());
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  const toggle = async (entry: CodexProfileEntry, exposed: boolean) => {
    try {
      await agentConfigApi.setCodexProfileExposed(entry.providerId, exposed);
      await reload();
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
    }
  };

  return (
    <section
      aria-labelledby="agent-codex-profiles"
      className="rounded-xl border border-border bg-muted/30 p-4"
    >
      <h2 id="agent-codex-profiles" className="font-medium">
        {t("agentConfig.codexProfiles.title")}
      </h2>
      <p className="mb-3 text-xs text-muted-foreground">
        {t("agentConfig.codexProfiles.description")}
      </p>
      {entries.length === 0 && (
        <p className="text-sm text-muted-foreground">
          {t("agentConfig.codexProfiles.empty")}
        </p>
      )}
      <ul className="space-y-2">
        {entries.map((entry) => (
          <li
            key={entry.providerId}
            className="flex items-center gap-3 rounded-lg border border-border bg-background/60 p-3"
          >
            <Switch
              checked={entry.exposed}
              aria-label={t("agentConfig.codexProfiles.expose", {
                name: entry.providerName,
              })}
              onCheckedChange={(v) => void toggle(entry, v)}
            />
            <div className="min-w-0 flex-1">
              <div className="text-sm font-medium">{entry.providerName}</div>
              <code className="block text-xs text-muted-foreground">
                codex --profile {entry.profileName}
              </code>
              {entry.exposed && entry.envKey && (
                <p className="text-[11px] text-muted-foreground">
                  {t("agentConfig.codexProfiles.envKey", {
                    name: entry.envKey,
                  })}
                </p>
              )}
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}
