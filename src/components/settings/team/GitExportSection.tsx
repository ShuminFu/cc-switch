import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { FolderOpen } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { settingsApi } from "@/lib/api";
import { teamSyncApi } from "@/lib/api/teamSync";
import { extractErrorMessage } from "@/utils/errorUtils";

const KEY = ["gitExport"] as const;

/**
 * TS-04: export the configuration (no secrets) as one readable file per
 * item to a folder, committed with git when available; import it back.
 */
export function GitExportSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data } = useQuery({
    queryKey: KEY,
    queryFn: teamSyncApi.getGitExport,
  });
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (data) setPath(data.repoPath);
  }, [data]);

  const save = async (enabled: boolean, repoPath: string) => {
    try {
      queryClient.setQueryData(
        KEY,
        await teamSyncApi.setGitExport(enabled, repoPath),
      );
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  const browse = async () => {
    const picked = await settingsApi.selectConfigDirectory(path || undefined);
    if (picked) {
      setPath(picked);
      await save(data?.enabled ?? false, picked);
    }
  };

  const run = async (kind: "export" | "import") => {
    setBusy(true);
    try {
      if (kind === "export") {
        const r = await teamSyncApi.runGitExport();
        toast.success(
          t(r.committed ? "teamSync.git.committed" : "teamSync.git.exported", {
            written: r.written,
            removed: r.removed,
          }),
        );
      } else {
        const r = await teamSyncApi.importGitConfig(path);
        toast.success(
          t("teamSync.git.imported", {
            imported: r.imported,
            unchanged: r.unchanged,
          }),
        );
        await queryClient.invalidateQueries();
      }
      await queryClient.invalidateQueries({ queryKey: KEY });
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  if (!data) return null;

  return (
    <section className="space-y-3">
      <p className="text-sm text-muted-foreground">
        {t("teamSync.git.description")}
      </p>
      <div className="flex items-center gap-2">
        <Switch
          id="git-export-enabled"
          checked={data.enabled}
          disabled={!path.trim()}
          onCheckedChange={(on) => void save(on, path)}
        />
        <label htmlFor="git-export-enabled" className="text-sm">
          {t("teamSync.git.auto")}
        </label>
      </div>
      <div className="flex gap-2">
        <Input
          aria-label={t("teamSync.git.folder")}
          placeholder={t("teamSync.git.folder")}
          value={path}
          onChange={(e) => setPath(e.target.value)}
          onBlur={() => {
            if (path !== data.repoPath) void save(data.enabled, path);
          }}
        />
        <Button
          variant="outline"
          size="icon"
          aria-label={t("teamSync.git.browse")}
          onClick={() => void browse()}
        >
          <FolderOpen className="size-4" />
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        {data.gitAvailable
          ? t("teamSync.git.gitFound")
          : t("teamSync.git.gitMissing")}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          disabled={busy || !path.trim()}
          onClick={() => void run("export")}
        >
          {t("teamSync.git.exportNow")}
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={busy || !path.trim()}
          onClick={() => void run("import")}
        >
          {t("teamSync.git.import")}
        </Button>
      </div>
      {data.lastExportAt != null && (
        <p className="text-xs text-muted-foreground">
          {t("teamSync.git.lastExport", {
            time: new Date(data.lastExportAt).toLocaleString(),
          })}
        </p>
      )}
      {data.lastError && (
        <p className="text-xs text-destructive">{data.lastError}</p>
      )}
    </section>
  );
}
