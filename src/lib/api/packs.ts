/**
 * Installable signed preset / usage-script packs (CCS-735).
 */
import { typedInvoke } from "./commands";

export interface PackScriptDecl {
  id: string;
  name: string;
  file: string;
  hosts: string[];
}

export interface PackSummary {
  id: string;
  name: string;
  version: string;
  vendor: string;
  description?: string | null;
  homepage?: string | null;
  signerName: string;
  signerKeyId: string;
  sha256: string;
  /** App id -> preset names. */
  presets: Record<string, string[]>;
  usageScripts: PackScriptDecl[];
  /** Version already installed (preview only). */
  installedVersion?: string;
}

export interface PackPreset {
  packId: string;
  packName: string;
  app: string;
  index: number;
  preset: Record<string, unknown>;
}

export interface PackVendorKey {
  name: string;
  keyId: string;
  builtin: boolean;
  publicKey: string;
}

export const packsApi = {
  async list(): Promise<PackSummary[]> {
    return await typedInvoke("list_packs");
  },
  async presets(): Promise<PackPreset[]> {
    return await typedInvoke("get_pack_presets");
  },
  async previewUrl(url: string): Promise<PackSummary> {
    return await typedInvoke("preview_pack_url", { url });
  },
  /** Opens a file picker; null when cancelled. */
  async previewFile(): Promise<PackSummary | null> {
    return await typedInvoke("preview_pack_file");
  },
  async install(sha256: string): Promise<PackSummary> {
    return await typedInvoke("install_staged_pack", { sha256 });
  },
  async uninstall(id: string): Promise<void> {
    return await typedInvoke("uninstall_pack", { id });
  },
  async vendorKeys(): Promise<PackVendorKey[]> {
    return await typedInvoke("list_pack_vendor_keys");
  },
  async addVendorKey(
    name: string,
    publicKey: string,
  ): Promise<PackVendorKey[]> {
    return await typedInvoke("add_pack_vendor_key", { name, publicKey });
  },
  async removeVendorKey(keyId: string): Promise<PackVendorKey[]> {
    return await typedInvoke("remove_pack_vendor_key", { keyId });
  },
  async applyUsageScript(args: {
    packId: string;
    scriptId: string;
    app: string;
    providerId: string;
  }): Promise<void> {
    return await typedInvoke("apply_pack_usage_script", args);
  },
};
