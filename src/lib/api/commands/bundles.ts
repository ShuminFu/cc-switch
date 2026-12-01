/**
 * Team bundles and provider packs.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type {
  OutdatedPackScript,
  PackPreset,
  PackScriptUpdateReport,
  PackSummary,
} from "../packs";
import type {
  BundleSelection,
  SigningKeyInfo,
  TeamBundleImportResult,
  TeamBundlePreview,
} from "../teamBundles";
import type { TrustedSigningKey, TrustPurpose } from "../trust";

export interface BundlesCommands {
  add_trusted_key: {
    args: { name: string; publicKey: string; purpose: TrustPurpose };
    result: TrustedSigningKey[];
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
      passphrase?: string;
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
      passphrase?: string;
    };
    result: TeamBundleImportResult;
  };
  install_staged_pack: {
    args: { sha256: string; allowDowngrade?: boolean };
    result: PackSummary;
  };
  list_outdated_pack_scripts: {
    args: void;
    result: OutdatedPackScript[];
  };
  list_packs: {
    args: void;
    result: PackSummary[];
  };
  list_trusted_keys: {
    args: void;
    result: TrustedSigningKey[];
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
    args: { path: string; passphrase?: string };
    result: TeamBundlePreview;
  };
  remove_trusted_key: {
    args: { keyId: string };
    result: boolean;
  };
  uninstall_pack: {
    args: { id: string };
    result: void;
  };
  update_pack_attached_scripts: {
    args: { packId?: string };
    result: PackScriptUpdateReport;
  };
}
