import { commands } from "@/types/generated/commands";
import type { SecretStatus } from "@/types/generated/SecretStatus";
export type { SecretStatus as SecureStorageStatus };

export const secureStorageApi = {
  status: () => commands.getSecureStorageStatus(),
  setEnabled: (enabled: boolean) => commands.setSecureStorage({ enabled }),
};
