import { commands } from "@/types/generated/commands";

export interface SecureStorageStatus {
  /** The user wants secrets in the OS keychain. */
  enabled: boolean;
  /** A working keychain was found on this system. */
  available: boolean;
  /** Why the keychain is unavailable. */
  reason: string | null;
}

export const secureStorageApi = {
  status: () => commands.getSecureStorageStatus<SecureStorageStatus>(),
  setEnabled: (enabled: boolean) =>
    commands.setSecureStorage<SecureStorageStatus>({ enabled }),
};
