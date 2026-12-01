/**
 * Hand-over of a team-bundle selection from the provider list to the team
 * bundle export (CCS-1320): the list stores the picked providers, opens
 * Settings, and the bundle section takes the request when it mounts (or
 * while it is mounted).
 */
import type { AppId } from "@/lib/api/types";
import type { BundleSelection } from "@/lib/api/teamBundles";

export interface BundleSelectionRequest {
  app: AppId;
  selection: BundleSelection;
}

let pending: BundleSelectionRequest | null = null;
const listeners = new Set<() => void>();

export function requestBundleSelection(app: AppId, providerIds: string[]) {
  pending = {
    app,
    selection: {
      providers: providerIds.map((id) => ({ app, id })),
      mcpServers: [],
      prompts: [],
      routing: [],
    },
  };
  listeners.forEach((listener) => listener());
}

/** The pending request, removed so it applies once. */
export function takeBundleSelectionRequest(): BundleSelectionRequest | null {
  const request = pending;
  pending = null;
  return request;
}

export function subscribeBundleSelectionRequests(
  listener: () => void,
): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
