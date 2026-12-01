/**
 * WebDAV/S3 sync, sync encryption and snapshots, config import/export
 * and database backups.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type { BackupScheduleStatus } from "../backupSchedule";
import type {
  FullExportSummary,
  FullRestoreReport,
  UnresolvedKeyRef,
} from "../fullBackup";
import type {
  BackupEntry,
  ConfigTransferResult,
  RemoteSnapshotHistoryEntry,
  SyncEncryptionStatus,
  SyncTarget,
  WebDavSyncResult,
  WebDavTestResult,
} from "../settings";
import type {
  RemoteSnapshotInfo,
  S3SyncSettings,
  WebDavSyncSettings,
} from "@/types";

export interface SyncCommands {
  clear_sync_passphrase: {
    args: void;
    result: SyncEncryptionStatus;
  };
  create_db_backup: {
    args: void;
    result: string;
  };
  delete_db_backup: {
    args: { filename: string };
    result: void;
  };
  export_config_to_file: {
    args: { filePath: string };
    result: ConfigTransferResult;
  };
  export_full_backup: {
    args: { passphrase: string; filePath?: string };
    result: FullExportSummary | null;
  };
  get_backup_schedule_status: {
    args: void;
    result: BackupScheduleStatus;
  };
  get_sync_encryption_status: {
    args: void;
    result: SyncEncryptionStatus;
  };
  import_config_from_file: {
    args: { filePath: string };
    result: ConfigTransferResult;
  };
  import_encrypted_backup: {
    args: { filePath?: string };
    result: string | null;
  };
  list_db_backups: {
    args: void;
    result: BackupEntry[];
  };
  list_remote_snapshots: {
    args: { target: SyncTarget };
    result: RemoteSnapshotHistoryEntry[];
  };
  list_unresolved_key_refs: {
    args: void;
    result: UnresolvedKeyRef[];
  };
  open_file_dialog: {
    args: void;
    result: string | null;
  };
  open_zip_file_dialog: {
    args: void;
    result: string | null;
  };
  reenter_provider_key: {
    args: { app: string; providerId: string; refId: string; key: string };
    result: void;
  };
  rename_db_backup: {
    args: { oldFilename: string; newName: string };
    result: string;
  };
  restore_db_backup: {
    args: { filename: string };
    result: string;
  };
  restore_full_backup: {
    args: { passphrase?: string; filePath?: string };
    result: FullRestoreReport | null;
  };
  restore_remote_snapshot: {
    args: { target: SyncTarget; snapshotId: string };
    result: WebDavSyncResult;
  };
  run_scheduled_backup_now: {
    args: void;
    result: BackupScheduleStatus;
  };
  s3_sync_download: {
    args: void;
    result: WebDavSyncResult;
  };
  s3_sync_fetch_remote_info: {
    args: void;
    result: RemoteSnapshotInfo | { empty: true };
  };
  s3_sync_save_settings: {
    args: {
      settings: S3SyncSettings;
      passwordTouched: boolean;
      plaintextOptOut?: boolean;
    };
    result: { success: boolean };
  };
  s3_sync_upload: {
    args: { force?: boolean; reinitialize?: boolean };
    result: WebDavSyncResult;
  };
  s3_test_connection: {
    args: { settings: S3SyncSettings; preserveEmptyPassword: boolean };
    result: WebDavTestResult;
  };
  save_file_dialog: {
    args: { defaultName: string };
    result: string | null;
  };
  set_sync_passphrase: {
    args: { passphrase: string };
    result: SyncEncryptionStatus;
  };
  sync_current_providers_live: {
    args: void;
    result: { success?: boolean; message?: string };
  };
  webdav_sync_download: {
    args: void;
    result: WebDavSyncResult;
  };
  webdav_sync_fetch_remote_info: {
    args: void;
    result: RemoteSnapshotInfo | { empty: true };
  };
  webdav_sync_save_settings: {
    args: {
      settings: WebDavSyncSettings;
      passwordTouched: boolean;
      plaintextOptOut?: boolean;
    };
    result: { success: boolean };
  };
  webdav_sync_upload: {
    args: { force?: boolean; reinitialize?: boolean };
    result: WebDavSyncResult;
  };
  webdav_test_connection: {
    args: { settings: WebDavSyncSettings; preserveEmptyPassword: boolean };
    result: WebDavTestResult;
  };
}
