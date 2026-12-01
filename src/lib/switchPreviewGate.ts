/**
 * Switch preview gate (CCS-716).
 *
 * `confirmSwitch` decides from the `switchPreviewMode` setting whether a
 * switch first shows the files it would write; when it does, it asks the
 * mounted `SwitchPreviewHost` to open the (lazy) preview dialog and
 * resolves with the user's choice. Without a host it never blocks a switch.
 */
import type { AppId } from "@/lib/api/types";
import type { SwitchPreviewMode } from "@/types";

export interface SwitchPreviewRequest {
  app: AppId;
  providerId: string;
  providerName: string;
  resolve: (confirmed: boolean) => void;
}

type Listener = (request: SwitchPreviewRequest) => void;

let listener: Listener | null = null;

const SEEN_KEY = "cc-switch:switch-preview-seen";

function readSeen(): Set<string> {
  try {
    const raw = localStorage.getItem(SEEN_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    return new Set(
      Array.isArray(parsed)
        ? parsed.filter((v): v is string => typeof v === "string")
        : [],
    );
  } catch {
    return new Set();
  }
}

function markSeen(id: string) {
  try {
    const seen = readSeen();
    seen.add(id);
    localStorage.setItem(SEEN_KEY, JSON.stringify([...seen]));
  } catch {
    // Per-device convenience only.
  }
}

/** Registers the dialog host; returns the unregister function. */
export function registerSwitchPreviewHost(next: Listener): () => void {
  listener = next;
  return () => {
    if (listener === next) listener = null;
  };
}

/** Whether a switch to `providerId` should be previewed first. */
export function shouldPreviewSwitch(
  mode: SwitchPreviewMode | undefined,
  app: AppId,
  providerId: string,
): boolean {
  if (mode === "always") return true;
  if (mode === "firstSwitch") return !readSeen().has(`${app}/${providerId}`);
  return false;
}

/**
 * Resolves `true` when the switch may proceed (no preview needed, or the
 * user confirmed it) and `false` when the user cancelled.
 */
export function confirmSwitch(
  mode: SwitchPreviewMode | undefined,
  app: AppId,
  providerId: string,
  providerName: string,
): Promise<boolean> {
  if (!listener || !shouldPreviewSwitch(mode, app, providerId)) {
    return Promise.resolve(true);
  }
  const host = listener;
  return new Promise<boolean>((resolve) => {
    // Settles once; later calls (a host cleaning up a request it already
    // answered) are ignored (CCS-1035).
    let settled = false;
    host({
      app,
      providerId,
      providerName,
      resolve: (confirmed) => {
        if (settled) return;
        settled = true;
        if (confirmed) markSeen(`${app}/${providerId}`);
        resolve(confirmed);
      },
    });
  });
}
