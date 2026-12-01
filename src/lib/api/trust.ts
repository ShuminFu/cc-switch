/** The one trust store for team bundle and preset pack keys (CCS-1204). */
import { typedInvoke } from "./commands";
import type { TrustPurpose } from "@/types/generated/ipc";
export type { TrustedSigningKey, TrustPurpose } from "@/types/generated/ipc";

export const trustApi = {
  list: () => typedInvoke("list_trusted_keys"),
  add: (name: string, publicKey: string, purpose: TrustPurpose) =>
    typedInvoke("add_trusted_key", { name, publicKey, purpose }),
  remove: (keyId: string) => typedInvoke("remove_trusted_key", { keyId }),
};
