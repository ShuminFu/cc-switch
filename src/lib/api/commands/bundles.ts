/**
 * Team bundles and provider packs.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type { PackPreset, PackSummary, PackVendorKey } from "../packs";
import type {
  BundleSelection,
  SigningKeyInfo,
  TeamBundleImportResult,
  TeamBundlePreview,
  TrustedBundleKey,
} from "../teamBundles";

export interface BundlesCommands {
  add_pack_vendor_key: {
    args: { name: string; publicKey: string };
    result: PackVendorKey[];
  };
  apply_pack_usage_script: {
    args: { packId: string; scriptId: string; app: string; providerId: string };
    result: void;
  };
  export_team_bundle: {
    args: {
      path: string;
      name: string;
      selection: BundleSelection;
      includeSecrets: boolean;
    };
    result: SigningKeyInfo;
  };
  generate_bundle_signing_key: {
    args: void;
    result: SigningKeyInfo;
  };
  get_bundle_signing_key: {
    args: void;
    result: SigningKeyInfo | null;
  };
  get_pack_presets: {
    args: void;
    result: PackPreset[];
  };
  import_team_bundle: {
    args: {
      path: string;
      selection: BundleSelection;
      trustSigner: boolean;
      allowUnusualEnv: boolean;
    };
    result: TeamBundleImportResult;
  };
  install_staged_pack: {
    args: { sha256: string };
    result: PackSummary;
  };
  list_pack_vendor_keys: {
    args: void;
    result: PackVendorKey[];
  };
  list_packs: {
    args: void;
    result: PackSummary[];
  };
  list_trusted_bundle_keys: {
    args: void;
    result: TrustedBundleKey[];
  };
  preview_pack_file: {
    args: void;
    result: PackSummary | null;
  };
  preview_pack_url: {
    args: { url: string };
    result: PackSummary;
  };
  preview_team_bundle: {
    args: { path: string };
    result: TeamBundlePreview;
  };
  remove_pack_vendor_key: {
    args: { keyId: string };
    result: PackVendorKey[];
  };
  remove_trusted_bundle_key: {
    args: { keyId: string };
    result: boolean;
  };
  uninstall_pack: {
    args: { id: string };
    result: void;
  };
}
