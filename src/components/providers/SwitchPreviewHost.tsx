/**
 * Mounts the switch preview dialog on demand (CCS-716). Only this small
 * host is in the startup bundle; the dialog is a lazy chunk.
 */
import { lazy, Suspense, useEffect, useState } from "react";
import {
  registerSwitchPreviewHost,
  type SwitchPreviewRequest,
} from "@/lib/switchPreviewGate";

// The dialog and its copy (feature locale) load on first use.
const SwitchPreviewDialog = lazy(() =>
  import("@/i18n/featureLocales").then(({ withFeatureLocale }) =>
    withFeatureLocale("lifecycle", () => import("./SwitchPreviewDialog"))(),
  ),
);

export function SwitchPreviewHost() {
  const [request, setRequest] = useState<SwitchPreviewRequest | null>(null);

  useEffect(
    () =>
      registerSwitchPreviewHost((next) => {
        setRequest((current) => {
          current?.resolve(false);
          return next;
        });
      }),
    [],
  );

  if (!request) return null;
  const finish = (confirmed: boolean) => {
    request.resolve(confirmed);
    setRequest(null);
  };
  return (
    <Suspense fallback={null}>
      <SwitchPreviewDialog
        app={request.app}
        providerId={request.providerId}
        providerName={request.providerName}
        onConfirm={() => finish(true)}
        onCancel={() => finish(false)}
      />
    </Suspense>
  );
}
