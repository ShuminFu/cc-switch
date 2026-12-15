import { invoke } from "./invoke";
import type { McpServerSpec } from "@/types";

export type ResourceType = "provider" | "prompt" | "mcp" | "skill";

/** What the user confirmed in the provider import dialog (CCS-140). */
export interface DeepLinkProviderConsent {
  /** Run the link's usage query script (stored disabled otherwise). */
  enableUsageScript: boolean;
  /** Non-allowlisted Claude env keys from `config` to keep. */
  allowedEnvKeys: string[];
  /** Codex entries that read local env to keep, by {@link CodexEnvEntry.key} (CCS-201). */
  allowedCodexEnvKeys: string[];
}

/**
 * A Codex provider entry of the link that makes Codex read a local environment
 * variable and send its value to the endpoint (CCS-201).
 */
export interface CodexEnvEntry {
  /** Consent id: `env_key` or `env_http_headers.<header>`. */
  key: string;
  /** Header the value is sent in; null for `env_key` (the bearer token). */
  header?: string | null;
  /** The local environment variable Codex reads. */
  envVar: string;
}

/** What a provider link writes, built by the backend import code (CCS-201). */
export interface ProviderDeeplinkPreview {
  /** Codex entries that read local env; each is left out unless confirmed. */
  codexEnvEntries: CodexEnvEntry[];
  /** Codex: the complete config.toml the import stores. */
  codexConfig?: string | null;
  /** Codex: provider-section keys left out as unknown settings. */
  codexDroppedKeys?: string[];
  /** Gemini: the complete env the import stores. */
  geminiEnv?: Record<string, unknown> | null;
}

export interface DeepLinkImportRequest {
  version: string;
  resource: ResourceType;

  // Common fields
  app?:
    | "claude"
    | "codex"
    | "gemini"
    | "grokbuild"
    | "opencode"
    | "openclaw"
    | "hermes";
  name?: string;
  enabled?: boolean;

  // Provider fields
  homepage?: string;
  endpoint?: string;
  apiKey?: string;
  icon?: string;
  model?: string;
  notes?: string;
  haikuModel?: string;
  sonnetModel?: string;
  opusModel?: string;

  // Prompt fields
  content?: string;
  description?: string;

  // MCP fields
  apps?: string; // "claude,codex,gemini"

  // Skill fields
  repo?: string;
  directory?: string;
  branch?: string;

  // Config file fields
  config?: string;
  configFormat?: string;
  configUrl?: string;

  // Usage script fields (v3.9+)
  usageEnabled?: boolean;
  usageScript?: string;
  usageApiKey?: string;
  usageBaseUrl?: string;
  usageAccessToken?: string;
  usageUserId?: string;
  usageAutoInterval?: number;
}

export interface McpImportResult {
  importedCount: number;
  importedIds: string[];
  failed: Array<{
    id: string;
    error: string;
  }>;
  /** Existing ids whose config differs: not imported, existing server untouched */
  conflicts?: Array<{
    id: string;
    error: string;
  }>;
}

/** One server from an MCP deep link, as parsed by the backend. */
export interface McpDeeplinkPreviewServer {
  id: string;
  /** The spec carried by the link. Ignored on import when `existing` is true. */
  server: McpServerSpec;
  /** A server with this id is already installed; only app enablement changes. */
  existing: boolean;
  /** The installed server has a different config: this one will not be imported. */
  conflict?: boolean;
  /** A stdio server: enabling it runs its command (needs {@link DeepLinkMcpConsent}). */
  runsCommand?: boolean;
}

/** What the user confirmed for an MCP link (CCS-201 follow-up). */
export interface DeepLinkMcpConsent {
  /** Enable the link's servers that run a command (saved disabled otherwise). */
  enableCommandServers: boolean;
}

/** Backend-parsed preview of an MCP deep link (same decoder as the import). */
export interface McpDeeplinkPreview {
  servers: McpDeeplinkPreviewServer[];
  targetApps: string[];
  /** True when the import will write the live CLI configs (link has enabled=true). */
  writesLiveConfig: boolean;
}

export type ImportResult =
  | { type: "provider"; id: string }
  | { type: "prompt"; id: string }
  | {
      type: "mcp";
      importedCount: number;
      importedIds: string[];
      failed: Array<{ id: string; error: string }>;
      conflicts?: Array<{ id: string; error: string }>;
    }
  | { type: "skill"; key: string };

/**
 * A deep-link outcome queued by the backend until the dialog takes it.
 * `url` in error entries is already redacted (query values removed).
 */
export type PendingDeeplink =
  | { kind: "import"; request: DeepLinkImportRequest }
  | { kind: "error"; url: string; error: string };

export const deeplinkApi = {
  /**
   * Take every deep-link request the backend queued since the last call
   * (oldest first), including links that arrived before the UI listened.
   */
  takePendingDeeplinks: async (): Promise<PendingDeeplink[]> => {
    return invoke("take_pending_deeplinks");
  },

  /**
   * Parse a deep link URL
   * @param url The ccswitch:// URL to parse
   * @returns Parsed deep link request
   */
  parseDeeplink: async (url: string): Promise<DeepLinkImportRequest> => {
    return invoke("parse_deeplink", { url });
  },

  /**
   * Merge configuration from Base64/URL into a deep link request
   * This is used to show the complete configuration in the confirmation dialog
   * @param request The deep link import request
   * @returns Merged deep link request with config fields populated
   */
  mergeDeeplinkConfig: async (
    request: DeepLinkImportRequest,
  ): Promise<DeepLinkImportRequest> => {
    return invoke("merge_deeplink_config", { request });
  },

  /**
   * Parse an MCP deep link with the backend's decoder so the confirmation shows
   * exactly what the import would write.
   */
  previewMcpDeeplink: async (
    request: DeepLinkImportRequest,
  ): Promise<McpDeeplinkPreview> => {
    return invoke("preview_mcp_deeplink", { request });
  },

  /**
   * What a provider link would write with `consent`: the complete Codex
   * config.toml or Gemini env, and the Codex entries that read local env.
   */
  previewProviderDeeplink: async (
    request: DeepLinkImportRequest,
    consent: DeepLinkProviderConsent,
  ): Promise<ProviderDeeplinkPreview> => {
    return invoke("preview_provider_deeplink", { request, consent });
  },

  /**
   * Import a resource from a deep link request (unified handler)
   * @param request The deep link import request
   * @returns Import result based on resource type
   */
  importFromDeeplink: async (
    request: DeepLinkImportRequest,
    consent?: DeepLinkProviderConsent,
    mcpConsent?: DeepLinkMcpConsent,
  ): Promise<ImportResult> => {
    return invoke("import_from_deeplink_unified", {
      request,
      consent: consent ?? null,
      mcpConsent: mcpConsent ?? null,
    });
  },
};
