import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { settingsApi } from "@/lib/api/settings";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  OPEN_SYNC_CONFLICT_EVENT,
  type OpenSyncConflictDetail,
  type SyncConflictInfo,
  type SyncTransport,
} from "@/lib/syncConflict";
import { SyncConflictDialog } from "./SyncConflictDialog";

/**
 * App-wide host for the sync conflict dialog (SYNC-F1). Opened from the
 * manual upload button and from the "auto-sync stopped: remote changed"
 * toast, so both paths share one implementation.
 */
export function SyncConflictHost() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [transport, setTransport] = useState<SyncTransport | null>(null);
  const [info, setInfo] = useState<SyncConflictInfo | null>(null);
  const [busy, setBusy] = useState<"keep_local" | "take_remote" | null>(null);

  useEffect(() => {
    const onOpen = (event: Event) => {
      const detail = (event as CustomEvent<OpenSyncConflictDetail>).detail;
      if (!detail) return;
      setTransport(detail.transport);
      if (detail.info) {
        setInfo(detail.info);
        return;
      }
      setInfo(null);
      settingsApi
        .syncCheckConflict(detail.transport)
        .then(setInfo)
        .catch((error) => {
          setTransport(null);
          toast.error(
            t("syncConflict.checkFailed", {
              error: extractErrorMessage(error),
            }),
          );
        });
    };
    window.addEventListener(OPEN_SYNC_CONFLICT_EVENT, onOpen);
    return () => window.removeEventListener(OPEN_SYNC_CONFLICT_EVENT, onOpen);
  }, [t]);

  const close = useCallback(() => {
    setTransport(null);
    setInfo(null);
  }, []);

  const keepLocal = useCallback(async () => {
    if (!transport) return;
    setBusy("keep_local");
    try {
      if (transport === "webdav") {
        await settingsApi.webdavSyncUpload();
      } else {
        await settingsApi.s3SyncUpload();
      }
      toast.success(t("syncConflict.keptLocal"));
      close();
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("syncConflict.actionFailed", { error: extractErrorMessage(error) }),
      );
    } finally {
      setBusy(null);
    }
  }, [close, queryClient, t, transport]);

  const takeRemote = useCallback(async () => {
    if (!transport) return;
    setBusy("take_remote");
    try {
      const result =
        transport === "webdav"
          ? await settingsApi.webdavSyncDownload()
          : await settingsApi.s3SyncDownload();
      toast.success(t("syncConflict.tookRemote"), {
        description: result.backupId
          ? t("syncConflict.backupCreated", { id: result.backupId })
          : undefined,
        duration: 8000,
        closeButton: true,
      });
      close();
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("syncConflict.actionFailed", { error: extractErrorMessage(error) }),
      );
    } finally {
      setBusy(null);
    }
  }, [close, queryClient, t, transport]);

  return (
    <SyncConflictDialog
      open={transport !== null && info !== null}
      info={info}
      busy={busy}
      onKeepLocal={() => void keepLocal()}
      onTakeRemote={() => void takeRemote()}
      onCancel={close}
    />
  );
}
