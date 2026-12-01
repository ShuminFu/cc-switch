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
  TrustedBundleKey,
} from "@/types/generated/ipc";

export const teamBundlesApi = {
  getSigningKey: () => typedInvoke("get_bundle_signing_key"),
  generateSigningKey: () => typedInvoke("generate_bundle_signing_key"),
  listTrustedKeys: () => typedInvoke("list_trusted_bundle_keys"),
  removeTrustedKey: (keyId: string) =>
    typedInvoke("remove_trusted_bundle_key", { keyId }),
  export: (
    path: string,
    name: string,
    selection: BundleSelection,
    includeSecrets: boolean,
  ) =>
    typedInvoke("export_team_bundle", {
      path,
      name,
      selection,
      includeSecrets,
    }),
  preview: (path: string) => typedInvoke("preview_team_bundle", { path }),
  import: (
    path: string,
    selection: BundleSelection,
    trustSigner: boolean,
    allowUnusualEnv: boolean,
  ) =>
    typedInvoke("import_team_bundle", {
      path,
      selection,
      trustSigner,
      allowUnusualEnv,
    }),
};
