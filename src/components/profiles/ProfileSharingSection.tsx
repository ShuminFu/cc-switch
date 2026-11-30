import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Copy, Upload } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";

import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { profilesApi } from "@/lib/api/profiles";
import { extractErrorMessage } from "@/utils/errorUtils";

type Shell = "bash" | "zsh" | "fish" | "pwsh";
const SHELLS: Shell[] = ["zsh", "bash", "fish", "pwsh"];
const RC_FILES: Record<Shell, string> = {
  zsh: "~/.zshrc",
  bash: "~/.bashrc",
  fish: "~/.config/fish/conf.d/cc-switch.fish",
  pwsh: "$PROFILE",
};

async function copy(text: string) {
  await navigator.clipboard.writeText(text);
}

/** FEAT-09: share projects as JSON and install the directory hook. */
export function ProfileSharingSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [json, setJson] = useState("");
  const [importing, setImporting] = useState(false);
  const [shell, setShell] = useState<Shell>("zsh");

  const fail = (error: unknown) =>
    toast.error(t("common.operationFailed"), {
      description: extractErrorMessage(error) || undefined,
    });

  const doImport = async () => {
    setImporting(true);
    try {
      const created = await profilesApi.importJson(json);
      await queryClient.invalidateQueries({ queryKey: ["profiles"] });
      toast.success(t("profiles.imported", { name: created.name }));
      setJson("");
    } catch (error) {
      fail(error);
    } finally {
      setImporting(false);
    }
  };

  const copyHook = async () => {
    try {
      await copy(await profilesApi.hookScript(shell));
      toast.success(t("profiles.hookCopied", { file: RC_FILES[shell] }));
    } catch (error) {
      fail(error);
    }
  };

  return (
    <div className="space-y-4 border-t px-6 py-4">
      <section className="space-y-2">
        <h4 className="text-sm font-medium">{t("profiles.importTitle")}</h4>
        <Textarea
          aria-label={t("profiles.importTitle")}
          placeholder={t("profiles.importPlaceholder")}
          value={json}
          onChange={(e) => setJson(e.target.value)}
          className="h-20 font-mono text-xs"
        />
        <Button
          size="sm"
          variant="outline"
          disabled={!json.trim() || importing}
          onClick={() => void doImport()}
        >
          <Upload className="mr-1.5 size-3.5" />
          {t("profiles.import")}
        </Button>
      </section>
      <section className="space-y-2">
        <h4 className="text-sm font-medium">{t("profiles.hookTitle")}</h4>
        <p className="text-xs text-muted-foreground">
          {t("profiles.hookDescription")}
        </p>
        <pre className="rounded bg-muted px-2 py-1 text-xs">
          {'profile = "My project"\nscope = "claude"'}
        </pre>
        <div className="flex items-center gap-2">
          <select
            aria-label={t("profiles.hookShell")}
            className="h-8 rounded-md border bg-background px-2 text-xs"
            value={shell}
            onChange={(e) => setShell(e.target.value as Shell)}
          >
            {SHELLS.map((s) => (
              <option key={s} value={s}>
                {s}
              </option>
            ))}
          </select>
          <Button size="sm" variant="outline" onClick={() => void copyHook()}>
            <Copy className="mr-1.5 size-3.5" />
            {t("profiles.copyHook")}
          </Button>
        </div>
      </section>
    </div>
  );
}

/** Copy one project's export JSON to the clipboard. */
export async function copyProfileExport(
  id: string,
  t: (key: string) => string,
) {
  try {
    await copy(await profilesApi.exportJson(id));
    toast.success(t("profiles.exportCopied"));
  } catch (error) {
    toast.error(t("common.operationFailed"), {
      description: extractErrorMessage(error) || undefined,
    });
  }
}
