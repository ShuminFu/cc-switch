/**
 * Mounts the switch preview dialog on demand (CCS-716). Only this small
 * host is in the startup bundle; the dialog is a lazy chunk.
 *
 * Every request resolves (CCS-1035): a superseded request, an unmount of
 * the host and a dialog chunk that fails to load (or throws) all resolve
 * `false`, the last with an error toast, so a switch never hangs.
 */
import {
  Component,
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { logError } from "@/lib/log";
import {
  registerSwitchPreviewHost,
  type SwitchPreviewRequest,
} from "@/lib/switchPreviewGate";

// The dialog and its copy (feature locale) load on first use. A failed
// load is not cached: the next request tries again.
const loadDialog = () =>
  lazy(() =>
    import("@/i18n/featureLocales").then(({ withFeatureLocale }) =>
      withFeatureLocale("lifecycle", () => import("./SwitchPreviewDialog"))(),
    ),
  );
let SwitchPreviewDialog = loadDialog();

class DialogBoundary extends Component<
  { onError: (error: unknown) => void; children: ReactNode },
  { failed: boolean }
> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: unknown) {
    this.props.onError(error);
  }

  render() {
    return this.state.failed ? null : this.props.children;
  }
}

export function SwitchPreviewHost() {
  const { t } = useTranslation();
  const [request, setRequest] = useState<SwitchPreviewRequest | null>(null);
  // The open request, settled outside state updaters (which StrictMode
  // runs twice).
  const pending = useRef<SwitchPreviewRequest | null>(null);

  const finish = useCallback((confirmed: boolean) => {
    const current = pending.current;
    pending.current = null;
    current?.resolve(confirmed);
    setRequest(null);
  }, []);

  useEffect(() => {
    const unregister = registerSwitchPreviewHost((next) => {
      pending.current?.resolve(false);
      pending.current = next;
      setRequest(next);
    });
    return () => {
      unregister();
      pending.current?.resolve(false);
      pending.current = null;
    };
  }, []);

  const onDialogError = useCallback(
    (error: unknown) => {
      logError("[SwitchPreview] dialog failed", error);
      SwitchPreviewDialog = loadDialog();
      toast.error(t("notifications.switchPreviewUnavailable"));
      finish(false);
    },
    [finish, t],
  );

  if (!request) return null;
  return (
    // A new boundary per request, so a failure does not stick.
    <DialogBoundary key={requestKey(request)} onError={onDialogError}>
      <Suspense fallback={null}>
        <SwitchPreviewDialog
          app={request.app}
          providerId={request.providerId}
          providerName={request.providerName}
          onConfirm={() => finish(true)}
          onCancel={() => finish(false)}
        />
      </Suspense>
    </DialogBoundary>
  );
}

const requestIds = new WeakMap<SwitchPreviewRequest, number>();
let nextRequestId = 0;
function requestKey(request: SwitchPreviewRequest): number {
  let id = requestIds.get(request);
  if (id === undefined) {
    id = ++nextRequestId;
    requestIds.set(request, id);
  }
  return id;
}
