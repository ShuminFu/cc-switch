/**
 * Installable signed preset / usage-script packs (CCS-735).
 */
import { typedInvoke } from "./commands";
import type * as G from "@/types/generated/ipc";
import type {
  OutdatedPackScript,
  PackScriptUpdateReport,
  PackSummary,
} from "@/types/generated/ipc";
import type { Refine } from "@/types/refine";

export type {
  OutdatedPackScript,
  PackScriptDecl,
  PackScriptUpdateReport,
  PackSummary,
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
  /** `allowDowngrade` confirms replacing a newer installed version. */
  async install(sha256: string, allowDowngrade = false): Promise<PackSummary> {
    return await typedInvoke("install_staged_pack", {
      sha256,
      allowDowngrade,
    });
  },
  /** Attached usage scripts whose pack has a different installed version. */
  async outdatedScripts(): Promise<OutdatedPackScript[]> {
    return await typedInvoke("list_outdated_pack_scripts");
  },
  /** "Update attached scripts" of one pack (CCS-1317). */
  async updateAttachedScripts(packId: string): Promise<PackScriptUpdateReport> {
    return await typedInvoke("update_pack_attached_scripts", { packId });
  },
  async uninstall(id: string): Promise<void> {
    return await typedInvoke("uninstall_pack", { id });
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
