/**
 * Scheduled and remote backups (CCS-721): status of the background
 * schedule, "back up now", and importing a downloaded encrypted remote copy.
 */
import { typedInvoke } from "./commands";

export interface BackupScheduleStatus {
  lastBackupAt?: string;
  lastBackupFile?: string;
  lastError?: string;
  lastRemoteAt?: string;
  lastRemoteTarget?: "webdav" | "s3" | string;
  lastRemoteError?: string;
  nextDueAt?: string;
}

export const backupScheduleApi = {
  async status(): Promise<BackupScheduleStatus> {
    return await typedInvoke("get_backup_schedule_status");
  },
  async runNow(): Promise<BackupScheduleStatus> {
    return await typedInvoke("run_scheduled_backup_now");
  },
  /** Opens a file picker; resolves to the imported file name or null. */
  async importEncrypted(): Promise<string | null> {
    return await typedInvoke("import_encrypted_backup", {});
  },
};
