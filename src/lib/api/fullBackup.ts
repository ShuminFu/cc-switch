/**
 * Complete backups (CCS-1318): an encrypted full export (database with
 * resolved keys, settings, switch history, packs), its restore, and
 * entering keys again that the keychain cannot resolve.
 */
import { typedInvoke } from "./commands";
export type {
  FullExportSummary,
  FullRestoreReport,
  UnresolvedKeyRef,
} from "@/types/generated/ipc";

export const fullBackupApi = {
  /** Opens a save dialog; null when cancelled. */
  export: (passphrase: string) =>
    typedInvoke("export_full_backup", { passphrase }),
  /**
   * Opens a file picker; null when cancelled. Without a passphrase the sync
   * passphrase is used (remote backups).
   */
  restore: (passphrase?: string) =>
    typedInvoke("restore_full_backup", { passphrase }),
  unresolvedKeys: () => typedInvoke("list_unresolved_key_refs"),
  reenterKey: (app: string, providerId: string, refId: string, key: string) =>
    typedInvoke("reenter_provider_key", { app, providerId, refId, key }),
};
