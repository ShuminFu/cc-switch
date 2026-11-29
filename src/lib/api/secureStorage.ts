import { invoke } from "@/lib/tauri";

export interface SecureStorageStatus {
  /** The user wants secrets in the OS keychain. */
  enabled: boolean;
  /** A working keychain was found on this system. */
  available: boolean;
  /** Why the keychain is unavailable. */
  reason: string | null;
}

export const secureStorageApi = {
  status: () => invoke<SecureStorageStatus>("get_secure_storage_status"),
  setEnabled: (enabled: boolean) =>
    invoke<SecureStorageStatus>("set_secure_storage", { enabled }),
};
