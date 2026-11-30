/** Signed team bundles (CCS-723). */
import { typedInvoke } from "./commands";
import type { McpServer, Provider } from "@/types";
import type { Prompt } from "./prompts";

export interface SigningKeyInfo {
  publicKey: string;
  keyId: string;
}

export interface TrustedBundleKey {
  keyId: string;
  publicKey: string;
}

export interface EntityRef {
  app: string;
  id: string;
}

export interface BundleSelection {
  providers: EntityRef[];
  mcpServers: string[];
  prompts: EntityRef[];
}

export interface TeamBundle {
  format: string;
  version: number;
  name: string;
  createdAt: string;
  secretsIncluded: boolean;
  providers: { app: string; provider: Provider }[];
  mcpServers: McpServer[];
  prompts: { app: string; prompt: Prompt }[];
}

export interface TeamBundlePreview {
  keyId: string;
  publicKey: string;
  ownKey: boolean;
  trusted: boolean;
  bundle: TeamBundle;
  unusualEnvKeys: string[];
}

export interface TeamBundleImportResult {
  providers: number;
  mcpServers: number;
  prompts: number;
}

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
