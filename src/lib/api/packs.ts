/**
 * Installable signed preset / usage-script packs (CCS-735).
 */
import { typedInvoke } from "./commands";
import type * as G from "@/types/generated/ipc";
import type { PackSummary, PackVendorKey } from "@/types/generated/ipc";
import type { Refine } from "@/types/refine";

export type {
  PackScriptDecl,
  PackSummary,
  PackVendorKey,
} from "@/types/generated/ipc";

/** A provider preset shipped by a pack. */
export type PackPreset = Refine<
  G.PackPreset,
  { preset: Record<string, unknown> }
>;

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
