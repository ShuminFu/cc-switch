import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import { collabApi, type BundlePreview } from "@/lib/api/collab";
import { teamSyncApi } from "@/lib/api/teamSync";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  BundlePreviewDialog,
  type BundleApplyRequest,
} from "./BundlePreviewDialog";

interface JoinTarget {
  name: string;
  url: string;
  publicKey: string;
}

/**
 * CL-04: `ccswitch://v1/team?url=…&pubkey=…&name=…` opens the bundle diff;
 * confirming subscribes to the team and applies the selected items.
 */
export function TeamJoinDialog() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [target, setTarget] = useState<JoinTarget | null>(null);
  const [preview, setPreview] = useState<BundlePreview | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let disposed = false;
    const unlisten = listen<DeepLinkImportRequest>(
      "deeplink-import",
      (event) => {
        const req = event.payload;
        if (disposed || req.resource !== "team") return;
        if (!req.teamUrl || !req.publicKey) return;
        const next = {
          name: req.name ?? "",
          url: req.teamUrl,
          publicKey: req.publicKey,
        };
        setTarget(next);
        collabApi
          .previewJoin(next.url, next.publicKey)
          .then(setPreview)
          .catch((error: unknown) => {
            setTarget(null);
            toast.error(
              t("teamSync.join.failed", { error: extractErrorMessage(error) }),
            );
          });
      },
    );
    return () => {
      disposed = true;
      void unlisten.then((off) => off()).catch(() => undefined);
    };
  }, [t]);

  const close = () => {
    setPreview(null);
    setTarget(null);
  };

  const join = async (req: BundleApplyRequest) => {
    if (!target || !preview) return;
    setBusy(true);
    try {
      const sub = await teamSyncApi.subscribe(
        target.name || preview.team,
        target.url,
        target.publicKey,
      );
      const result = await teamSyncApi.applyBundle(
        sub.id,
        preview.bundleVersion,
        req.selected,
        req.secrets,
        req.overrides,
      );
      close();
      toast.success(
        t("teamSync.join.joined", {
          team: preview.team,
          count: result.applied.length,
        }),
      );
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  return (
    <BundlePreviewDialog
      preview={preview}
      overrides={[]}
      busy={busy}
      confirmLabel={t("teamSync.join.confirm")}
      onApply={(req) => void join(req)}
      onCancel={close}
    />
  );
}
