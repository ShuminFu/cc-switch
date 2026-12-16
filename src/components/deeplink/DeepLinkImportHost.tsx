import { lazy, Suspense, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { type DeepLinkImportRequest, deeplinkApi } from "@/lib/api/deeplink";
import type { DeepLinkImportRequestV2 } from "./api";

interface DeeplinkError {
  url: string;
  error: string;
}

// The review dialog (with its bundle/MCP/prompt confirmations and risk
// helpers) is a separate chunk, loaded when the first link arrives (CCS-094).
const LazyDeepLinkImportDialog = lazy(() =>
  import("./DeepLinkImportDialog").then((module) => ({
    default: module.DeepLinkImportDialog,
  })),
);

/**
 * Always-mounted deep-link inbox: listens for `deeplink-import` /
 * `deeplink-error`, signals readiness to the backend (which hands over a link
 * that arrived during cold start) and queues requests. The review dialog is
 * mounted only once there is something to review.
 */
export function DeepLinkImportHost() {
  const { t } = useTranslation();
  const [queue, setQueue] = useState<DeepLinkImportRequestV2[]>([]);
  const [dialogNeeded, setDialogNeeded] = useState(false);

  useEffect(() => {
    const showRequest = (payload: DeepLinkImportRequestV2) => {
      setQueue((current) => [...current, payload]);
      setDialogNeeded(true);
    };

    const showError = (payload: DeeplinkError) => {
      console.error("Deep link error:", payload);
      toast.error(t("deeplink.parseError"), {
        description: payload.error,
      });
    };

    // Listen for deep link import events
    const unlistenImport = listen<DeepLinkImportRequest>(
      "deeplink-import",
      (event) => showRequest(event.payload),
    );

    // Listen for deep link error events
    const unlistenError = listen<DeeplinkError>("deeplink-error", (event) =>
      showError(event.payload),
    );

    // Once both listeners exist, tell the backend and pick up any link that
    // arrived before the webview was listening (cold start, lightweight mode).
    Promise.all([unlistenImport, unlistenError])
      .then(() => deeplinkApi.frontendReady())
      .then((pending) => {
        if (pending?.kind === "import") {
          void showRequest(pending.request);
        } else if (pending?.kind === "error") {
          showError(pending);
        }
      })
      .catch((error) => {
        console.error("Failed to fetch pending deep link:", error);
      });

    return () => {
      unlistenImport.then((fn) => fn());
      unlistenError.then((fn) => fn());
    };
  }, [t]);

  if (!dialogNeeded) return null;
  return (
    <Suspense fallback={null}>
      <LazyDeepLinkImportDialog queue={queue} setQueue={setQueue} />
    </Suspense>
  );
}
