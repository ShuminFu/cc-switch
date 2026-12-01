/** Signed team bundles (CCS-723). */
import { typedInvoke } from "./commands";
import type { BundleSelection } from "@/types/generated/ipc";
export type {
  BundleSelection,
  EntityRef,
  SigningKeyInfo,
  TeamBundle,
  TeamBundleImportResult,
  TeamBundlePreview,
} from "@/types/generated/ipc";

export const teamBundlesApi = {
  getSigningKey: () => typedInvoke("get_bundle_signing_key"),
  generateSigningKey: () => typedInvoke("generate_bundle_signing_key"),
  export: (
    path: string,
    name: string,
    selection: BundleSelection,
    includeSecrets: boolean,
    passphrase?: string,
  ) =>
    typedInvoke("export_team_bundle", {
      path,
      name,
      selection,
      includeSecrets,
      passphrase,
    }),
  /** An encrypted bundle (CCS-1317) needs its passphrase. */
  preview: (path: string, passphrase?: string) =>
    typedInvoke("preview_team_bundle", { path, passphrase }),
  import: (
    path: string,
    selection: BundleSelection,
    trustSigner: boolean,
    allowUnusualEnv: boolean,
    passphrase?: string,
  ) =>
    typedInvoke("import_team_bundle", {
      path,
      selection,
      trustSigner,
      allowUnusualEnv,
      passphrase,
    }),
};
