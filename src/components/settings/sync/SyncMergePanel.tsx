import { useCallback, useEffect, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { GitMerge, Laptop, RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import {
  SYNC_BACKGROUND_EVENT,
  teamSyncApi,
  type ConflictSide,
  type SyncBackgroundEvent,
  type SyncConflict,
  type SyncOutcome,
  type SyncPreferences,
} from "@/lib/api/teamSync";
import { getErrorCode } from "@/lib/tauri";
import { extractErrorMessage } from "@/utils/errorUtils";
import { PassphraseDialog } from "./PassphraseDialog";
import { SyncConflictDialog } from "./SyncConflictDialog";

const PREFS_KEY = ["syncPreferences"] as const;
const UNSYNCED_KEY = ["syncUnsynced"] as const;
const DEVICES_KEY = ["syncDevices"] as const;

/**
 * TS-01 / TS-02 / TS-05: record-level merge sync, background sync,
 * conflicts, devices and passphrase rotation for the configured
 * WebDAV/S3 remote.
 */
export function SyncMergePanel() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: prefs } = useQuery({
    queryKey: PREFS_KEY,
    queryFn: teamSyncApi.getPreferences,
  });
  const { data: unsynced } = useQuery({
    queryKey: UNSYNCED_KEY,
    queryFn: teamSyncApi.unsyncedCount,
  });
  const [conflicts, setConflicts] = useState<SyncConflict[]>([]);
  const [syncing, setSyncing] = useState(false);
  const [askPassphrase, setAskPassphrase] = useState(false);
  const [rotateOpen, setRotateOpen] = useState(false);
  const [showDevices, setShowDevices] = useState(false);

  const devices = useQuery({
    queryKey: DEVICES_KEY,
    queryFn: teamSyncApi.listDevices,
    enabled: showDevices,
    retry: false,
  });

  const savePrefs = useMutation({
    mutationFn: (next: SyncPreferences) => teamSyncApi.setPreferences(next),
    onSuccess: (next) => queryClient.setQueryData(PREFS_KEY, next),
    meta: { toastOnError: true },
  });

  const report = useCallback(
    (outcome: SyncOutcome | null) => {
      if (!outcome) return;
      if (outcome.status === "conflicts") {
        setConflicts(outcome.conflicts);
        return;
      }
      setConflicts([]);
      toast.success(
        t(`teamSync.outcome.${outcome.status}`, {
          applied: outcome.appliedRemote,
          kept: outcome.keptLocal,
        }),
      );
    },
    [t],
  );

  const runSync = useCallback(
    async (resolutions?: Record<string, ConflictSide>) => {
      setSyncing(true);
      try {
        report(await teamSyncApi.syncNow(resolutions));
        await queryClient.invalidateQueries();
      } catch (error) {
        if (getErrorCode(error) === "sync.passphrase_rotated") {
          setAskPassphrase(true);
        } else {
          toast.error(
            t("teamSync.syncFailed", { error: extractErrorMessage(error) }),
          );
        }
      } finally {
        setSyncing(false);
      }
    },
    [queryClient, report, t],
  );

  useEffect(() => {
    let disposed = false;
    const unlisten = listen<SyncBackgroundEvent>(
      SYNC_BACKGROUND_EVENT,
      (event) => {
        if (disposed) return;
        const status = event.payload?.status;
        if (status === "passphraseRotated") {
          setAskPassphrase(true);
        } else if (status === "conflicts") {
          toast.warning(t("teamSync.backgroundConflicts"), {
            action: {
              label: t("teamSync.resolve"),
              onClick: () => void runSync(),
            },
          });
        } else if (status === "remoteApplied" || status === "merged") {
          void queryClient.invalidateQueries();
        }
      },
    );
    return () => {
      disposed = true;
      void unlisten.then((off) => off()).catch(() => undefined);
    };
  }, [queryClient, runSync, t]);

  const acceptPassphrase = async (passphrase: string) => {
    try {
      await teamSyncApi.acceptPassphrase(passphrase);
      setAskPassphrase(false);
      toast.success(t("teamSync.passphrase.accepted"));
      await runSync();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  const rotate = async (passphrase: string) => {
    try {
      await teamSyncApi.rotatePassphrase(passphrase);
      setRotateOpen(false);
      toast.success(t("teamSync.passphrase.rotated"));
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  if (!prefs) return null;
  const merge = prefs.syncMode === "merge";

  return (
    <section
      className="mt-6 space-y-3 rounded-lg border border-border/60 p-4"
      aria-labelledby="sync-merge-title"
    >
      <header className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <GitMerge className="size-4 text-blue-500" />
          <h4 id="sync-merge-title" className="text-sm font-medium">
            {t("teamSync.merge.title")}
          </h4>
        </div>
        <Switch
          aria-label={t("teamSync.merge.title")}
          checked={merge}
          onCheckedChange={(on) =>
            savePrefs.mutate({ ...prefs, syncMode: on ? "merge" : "snapshot" })
          }
        />
      </header>
      <p className="text-xs text-muted-foreground">
        {merge
          ? t("teamSync.merge.descriptionOn")
          : t("teamSync.merge.descriptionOff")}
      </p>

      <div className="flex flex-wrap items-center gap-3">
        <Switch
          id="sync-background"
          aria-label={t("teamSync.background.title")}
          checked={prefs.backgroundPoll}
          onCheckedChange={(on) =>
            savePrefs.mutate({ ...prefs, backgroundPoll: on })
          }
        />
        <label htmlFor="sync-background" className="text-xs">
          {t("teamSync.background.title")}
        </label>
        <Input
          type="number"
          min={1}
          className="h-8 w-20 text-xs"
          aria-label={t("teamSync.background.interval")}
          value={prefs.pollIntervalMinutes}
          disabled={!prefs.backgroundPoll}
          onChange={(e) => {
            const n = Number(e.target.value);
            if (Number.isFinite(n) && n >= 1) {
              savePrefs.mutate({ ...prefs, pollIntervalMinutes: n });
            }
          }}
        />
        <span className="text-xs text-muted-foreground">
          {t("teamSync.background.minutes")}
        </span>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("teamSync.background.description")}
      </p>

      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          disabled={syncing || !merge}
          onClick={() => void runSync()}
        >
          <RefreshCw
            className={syncing ? "size-3.5 animate-spin" : "size-3.5"}
          />
          {t("teamSync.syncNow")}
        </Button>
        <span className="text-xs text-muted-foreground" data-testid="unsynced">
          {t("teamSync.unsynced", { count: unsynced ?? 0 })}
        </span>
      </div>

      <div className="space-y-2 border-t border-border/50 pt-3">
        <div className="flex flex-wrap items-center gap-2">
          <Laptop className="size-4 text-muted-foreground" />
          <span className="text-sm font-medium">
            {t("teamSync.devices.title")}
          </span>
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              setShowDevices(true);
              void devices.refetch();
            }}
          >
            {t("teamSync.devices.show")}
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={() => setRotateOpen(true)}
          >
            {t("teamSync.devices.rotate")}
          </Button>
        </div>
        <p className="text-xs text-muted-foreground">
          {t("teamSync.devices.description")}
        </p>
        {showDevices && devices.isError && (
          <p className="text-xs text-destructive">
            {extractErrorMessage(devices.error)}
          </p>
        )}
        {showDevices && (devices.data ?? []).length > 0 && (
          <ul className="space-y-1" aria-label={t("teamSync.devices.title")}>
            {(devices.data ?? []).map((d) => (
              <li
                key={d.deviceId}
                className="flex flex-wrap items-center justify-between gap-2 rounded border border-border/50 px-2 py-1 text-xs"
              >
                <span className="font-medium">
                  {d.name}
                  {d.current && (
                    <span className="ml-1 text-emerald-600 dark:text-emerald-400">
                      {t("teamSync.devices.thisDevice")}
                    </span>
                  )}
                </span>
                <span className="text-muted-foreground">
                  {t("teamSync.devices.lastSeen", {
                    time: new Date(d.lastSeen).toLocaleString(),
                    version: d.appVersion,
                    platform: d.platform,
                  })}
                </span>
                {d.needsPassphrase && (
                  <span className="text-amber-600 dark:text-amber-400">
                    {t("teamSync.devices.needsPassphrase")}
                  </span>
                )}
              </li>
            ))}
          </ul>
        )}
      </div>

      <SyncConflictDialog
        open={conflicts.length > 0}
        conflicts={conflicts}
        busy={syncing}
        onResolve={(resolutions) => void runSync(resolutions)}
        onCancel={() => setConflicts([])}
      />
      <PassphraseDialog
        open={askPassphrase}
        title={t("teamSync.passphrase.promptTitle")}
        description={t("teamSync.passphrase.promptDescription")}
        confirmLabel={t("common.confirm")}
        onSubmit={(p) => void acceptPassphrase(p)}
        onCancel={() => setAskPassphrase(false)}
      />
      <PassphraseDialog
        open={rotateOpen}
        confirmTwice
        title={t("teamSync.passphrase.rotateTitle")}
        description={t("teamSync.passphrase.rotateDescription")}
        confirmLabel={t("teamSync.passphrase.rotateConfirm")}
        onSubmit={(p) => void rotate(p)}
        onCancel={() => setRotateOpen(false)}
      />
    </section>
  );
}
