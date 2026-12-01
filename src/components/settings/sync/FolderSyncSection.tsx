import { useEffect, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { FolderSync, TriangleAlert } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { settingsApi } from "@/lib/api";
import { collabApi, type FolderSyncSettings } from "@/lib/api/collab";
import { toast } from "@/lib/toast";

const KEY = ["folderSync"] as const;

/**
 * CL-06: merge sync through a folder kept in step by iCloud Drive, Dropbox,
 * OneDrive or a network share. Used when no WebDAV/S3 remote is enabled.
 */
export function FolderSyncSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data } = useQuery({
    queryKey: KEY,
    queryFn: collabApi.getFolderSync,
  });
  const [path, setPath] = useState("");

  useEffect(() => {
    if (data) setPath(data.path);
  }, [data]);

  const save = useMutation({
    mutationFn: (
      next: Pick<FolderSyncSettings, "enabled" | "path" | "autoSync">,
    ) => collabApi.setFolderSync(next.enabled, next.path, next.autoSync),
    onSuccess: (next) => {
      queryClient.setQueryData(KEY, next);
      toast.success(t("teamSync.folder.saved"));
    },
    meta: { toastOnError: true },
  });

  if (!data) return null;

  const browse = async () => {
    const picked = await settingsApi.pickDirectory(path || undefined);
    if (picked) setPath(picked);
  };

  return (
    <section
      className="mt-6 space-y-3 rounded-lg border border-border/60 p-4"
      data-setting-id="folderSync"
      aria-labelledby="folder-sync-title"
    >
      <header className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <FolderSync className="size-4 text-blue-500" />
          <h4 id="folder-sync-title" className="text-sm font-medium">
            {t("teamSync.folder.title")}
          </h4>
        </div>
        <Switch
          aria-label={t("teamSync.folder.enabled")}
          checked={data.enabled}
          disabled={save.isPending || (!data.enabled && !path.trim())}
          onCheckedChange={(enabled) =>
            save.mutate({ enabled, path, autoSync: data.autoSync })
          }
        />
      </header>
      <p className="text-xs text-muted-foreground">
        {t("teamSync.folder.description")}
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <Input
          className="h-8 min-w-0 flex-1 text-xs"
          aria-label={t("teamSync.folder.path")}
          placeholder={t("teamSync.folder.path")}
          value={path}
          onChange={(e) => setPath(e.target.value)}
        />
        <Button size="sm" variant="outline" onClick={() => void browse()}>
          {t("teamSync.folder.browse")}
        </Button>
        <Button
          size="sm"
          disabled={save.isPending || !path.trim() || path === data.path}
          onClick={() =>
            save.mutate({
              enabled: data.enabled,
              path,
              autoSync: data.autoSync,
            })
          }
        >
          {t("common.save")}
        </Button>
      </div>
      <div className="flex items-center gap-2">
        <Switch
          id="folder-sync-auto"
          checked={data.autoSync}
          disabled={save.isPending}
          onCheckedChange={(autoSync) =>
            save.mutate({ enabled: data.enabled, path: data.path, autoSync })
          }
        />
        <label htmlFor="folder-sync-auto" className="text-xs">
          {t("teamSync.folder.autoSync")}
        </label>
      </div>
      {data.lastSyncAt != null && (
        <p className="text-xs text-muted-foreground">
          {t("teamSync.folder.lastSync", {
            time: new Date(data.lastSyncAt * 1000).toLocaleString(),
          })}
        </p>
      )}
      {data.lastError && (
        <p className="text-xs text-destructive">{data.lastError}</p>
      )}
      {data.conflictCopies.length > 0 && (
        <div
          className="space-y-1 rounded border border-amber-500/40 bg-amber-500/5 p-2 text-xs"
          role="status"
        >
          <p className="flex items-center gap-1 font-medium text-amber-700 dark:text-amber-400">
            <TriangleAlert className="size-3.5" />
            {t("teamSync.folder.conflictCopies", {
              count: data.conflictCopies.length,
            })}
          </p>
          <ul className="list-inside list-disc font-mono">
            {data.conflictCopies.map((name) => (
              <li key={name}>{name}</li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}
