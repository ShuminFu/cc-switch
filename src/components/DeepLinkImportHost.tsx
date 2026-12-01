/**
 * Deep link import host (CCS-1104). The backend does not buffer
 * `deeplink-import`, so the listeners are registered at startup here; only
 * the (large) confirmation dialog is a lazy chunk, loaded with the first
 * request.
 */
import { lazy, Suspense, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { deeplinkApi, type DeepLinkImportRequest } from "@/lib/api/deeplink";
import { logError } from "@/lib/log";

const DeepLinkImportDialog = lazy(() =>
  import("./DeepLinkImportDialog").then((m) => ({
    default: m.DeepLinkImportDialog,
  })),
);

interface DeeplinkError {
  url: string;
  error: string;
}

export function DeepLinkImportHost() {
  const { t } = useTranslation();
  const [request, setRequest] = useState<DeepLinkImportRequest | null>(null);
  const [open, setOpen] = useState(false);

  // Request sequence: only the newest deep link may write state, so an
  // older request whose merge resolves later cannot replace it (CCS-125).
  const requestSeqRef = useRef(0);

  // useTauriEvent logs a failed subscription (CCS-1030) and always calls
  // the latest handler, so a language change needs no resubscription.
  useTauriEvent<DeepLinkImportRequest>("deeplink-import", async (payload) => {
    const seq = ++requestSeqRef.current;
    const isLatest = () => seq === requestSeqRef.current;

    // If config is present, merge it to get the complete configuration
    if (payload.config || payload.configUrl) {
      try {
        const mergedRequest = await deeplinkApi.mergeDeeplinkConfig(payload);
        if (!isLatest()) return;
        setRequest(mergedRequest);
      } catch (error) {
        if (!isLatest()) return;
        logError("Failed to merge config:", error);
        toast.error(t("deeplink.configMergeError"), {
          description: error instanceof Error ? error.message : String(error),
        });
        // Fall back to original request
        setRequest(payload);
      }
    } else {
      setRequest(payload);
    }

    setOpen(true);
  });

  useTauriEvent<DeeplinkError>("deeplink-error", (payload) => {
    logError("Deep link error:", payload);
    toast.error(t("deeplink.parseError"), {
      description: payload.error,
    });
  });

  if (!request) return null;
  return (
    <Suspense fallback={null}>
      <DeepLinkImportDialog
        request={request}
        open={open}
        onOpenChange={setOpen}
      />
    </Suspense>
  );
}
