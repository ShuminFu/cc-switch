import { commands } from "@/types/generated/commands";
import type { BundleApplyResult } from "@/types/generated/BundleApplyResult";
import type { BundleChange } from "@/types/generated/BundleChange";
import type { BundleItemDiff } from "@/types/generated/BundleItemDiff";
import type { BundlePreview } from "@/types/generated/BundlePreview";
import type { ConflictField } from "@/types/generated/ConflictField";
import type { ConflictSide } from "@/types/generated/ConflictSide";
import type { GitExportResult } from "@/types/generated/GitExportResult";
import type { GitExportSettings } from "@/types/generated/GitExportSettings";
import type { GitImportResult } from "@/types/generated/GitImportResult";
import type { KeyRotationResult } from "@/types/generated/KeyRotationResult";
import type { KeyUsage } from "@/types/generated/KeyUsage";
import type { KeyUsageProvider } from "@/types/generated/KeyUsageProvider";
import type { ScheduledBackupEntry } from "@/types/generated/ScheduledBackupEntry";
import type { ScheduledBackupSettings } from "@/types/generated/ScheduledBackupSettings";
import type { SyncConflict } from "@/types/generated/SyncConflict";
import type { SyncDevice } from "@/types/generated/SyncDevice";
import type { SyncMode } from "@/types/generated/SyncMode";
import type { SyncOutcome } from "@/types/generated/SyncOutcome";
import type { SyncOutcomeStatus } from "@/types/generated/SyncOutcomeStatus";
import type { SyncPreferences } from "@/types/generated/SyncPreferences";
import type { TeamSubscription } from "@/types/generated/TeamSubscription";

export type {
  BundleApplyResult,
  BundleChange,
  BundleItemDiff,
  BundlePreview,
  ConflictField,
  ConflictSide,
  GitExportResult,
  GitExportSettings,
  GitImportResult,
  KeyRotationResult,
  KeyUsage,
  KeyUsageProvider,
  ScheduledBackupEntry,
  ScheduledBackupSettings,
  SyncConflict,
  SyncDevice,
  SyncMode,
  SyncOutcome,
  SyncOutcomeStatus,
  SyncPreferences,
  TeamSubscription,
};

/** Emitted by the background sync (TS-02) and auto merge (TS-01). */
export const SYNC_BACKGROUND_EVENT = "sync-background-updated";

export interface SyncBackgroundEvent {
  status: SyncOutcomeStatus | "passphraseRotated";
  changes?: number;
  error?: string;
}

export interface ScheduledBackupInput {
  enabled: boolean;
  folder: string;
  intervalHours: number;
  retain: number;
  passphrase?: string;
}

/** IPC for the N3 team & sync tickets (TS-01 … TS-07). */
export const teamSyncApi = {
  // TS-01 / TS-02
  getPreferences: () => commands.getSyncPreferences(),
  setPreferences: (prefs: SyncPreferences) =>
    commands.setSyncPreferences(prefs),
  syncNow: (resolutions?: Record<string, ConflictSide>) =>
    commands.syncNow(resolutions),
  unsyncedCount: () => commands.getUnsyncedChangeCount(),
  // TS-05
  listDevices: () => commands.listSyncDevices(),
  rotatePassphrase: (newPassphrase: string) =>
    commands.rotateSyncPassphrase(newPassphrase),
  acceptPassphrase: (passphrase: string) =>
    commands.acceptSyncPassphrase(passphrase),
  // TS-03
  listSubscriptions: () => commands.listTeamSubscriptions(),
  subscribe: (name: string, url: string, publicKey: string) =>
    commands.subscribeTeamBundle(name, url, publicKey),
  unsubscribe: (id: string) => commands.unsubscribeTeamBundle(id),
  previewBundle: (id: string) => commands.previewTeamBundle(id),
  applyBundle: (
    id: string,
    bundleVersion: number,
    selected: string[],
    secrets?: Record<string, Record<string, string>>,
    overrides?: string[],
  ) =>
    commands.applyTeamBundle(id, bundleVersion, selected, secrets, overrides),
  exportBundle: (team: string, bundleVersion: number, path: string) =>
    commands.exportTeamBundle(team, bundleVersion, path),
  // TS-04
  getGitExport: () => commands.getGitExportSettings(),
  setGitExport: (enabled: boolean, repoPath: string) =>
    commands.setGitExportSettings(enabled, repoPath),
  runGitExport: () => commands.runGitExport(),
  importGitConfig: (path?: string) => commands.importGitConfig(path),
  // TS-06
  getScheduledBackup: () => commands.getScheduledBackupSettings(),
  setScheduledBackup: (input: ScheduledBackupInput) =>
    commands.setScheduledBackupSettings(
      input.enabled,
      input.folder,
      input.intervalHours,
      input.retain,
      input.passphrase,
    ),
  runScheduledBackup: () => commands.runScheduledBackup(),
  listScheduledBackups: () => commands.listScheduledBackups(),
  restoreScheduledBackup: (fileName: string) =>
    commands.restoreScheduledBackup(fileName),
  // TS-07
  listKeyUsages: () => commands.listApiKeyUsages(),
  rotateKey: (keyHash: string, newKey: string, dryRun: boolean) =>
    commands.rotateApiKey(keyHash, newKey, dryRun),
};
