import { commands } from "@/types/generated/commands";
import type { BulkDeleteResult } from "@/types/generated/BulkDeleteResult";
import type { BulkFailure } from "@/types/generated/BulkFailure";
import type { DetectedCli } from "@/types/generated/DetectedCli";
import type { ImportApplyResult } from "@/types/generated/ImportApplyResult";
import type { ImportCandidate } from "@/types/generated/ImportCandidate";
import type { LiveChangePreview } from "@/types/generated/LiveChangePreview";
import type { LiveDrift } from "@/types/generated/LiveDrift";
import type { LiveFileChange } from "@/types/generated/LiveFileChange";
import type { ProviderRuntimeState } from "@/types/generated/ProviderRuntimeState";
import type { ProviderRuntimeStatus } from "@/types/generated/ProviderRuntimeStatus";
import type { ResourceTags } from "@/types/generated/ResourceTags";
import type { AppId } from "./types";

export type {
  BulkDeleteResult,
  BulkFailure,
  DetectedCli,
  ImportApplyResult,
  ImportCandidate,
  LiveChangePreview,
  LiveDrift,
  LiveFileChange,
  ProviderRuntimeState,
  ProviderRuntimeStatus,
  ResourceTags,
};

/** Event emitted by the backend when a live config drifts (UX-08). */
export const LIVE_CONFIG_DRIFT_EVENT = "live-config-drift";

export type DriftAction = "keep" | "restore" | "dismiss";
export type ResourceTagKind = "skill" | "prompt";

/** IPC for the N5 UX tickets (UX-02/04/05/06/07/08). */
export const uxApi = {
  previewSwitch: (app: AppId, id: string) =>
    commands.previewProviderSwitch(app, id),
  deleteProviders: (app: AppId, ids: string[]) =>
    commands.deleteProvidersBulk(app, ids),
  restoreTrashItems: (ids: string[]) => commands.restoreTrashItems(ids),
  setFailover: (app: AppId, ids: string[], inQueue: boolean) =>
    commands.setProvidersFailover(app, ids, inQueue),
  exportProviders: (app: AppId, ids: string[]) =>
    commands.exportProviders(app, ids),
  updateProviderTags: (
    app: AppId,
    ids: string[],
    add: string[],
    remove: string[] = [],
  ) => commands.updateProviderTags(app, ids, add, remove),
  getResourceTags: () => commands.getResourceTags(),
  setResourceTags: (kind: ResourceTagKind, id: string, tags: string[]) =>
    commands.setResourceTags(kind, id, tags),
  getProviderStatuses: (app: AppId) => commands.getProviderStatuses(app),
  scanImportCandidates: (envFiles?: string[]) =>
    commands.scanImportCandidates(envFiles),
  applyImportCandidates: (keys: string[], envFiles?: string[]) =>
    commands.applyImportCandidates(keys, envFiles),
  detectInstalledClis: () => commands.detectInstalledClis(),
  getLiveConfigDrift: () => commands.getLiveConfigDrift(),
  resolveLiveConfigDrift: (app: string, action: DriftAction) =>
    commands.resolveLiveConfigDrift(app, action),
};
