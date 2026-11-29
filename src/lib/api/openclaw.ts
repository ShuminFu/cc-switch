import { typedInvoke } from "./commands";
import type {
  OpenClawDefaultModel,
  OpenClawModelCatalogEntry,
  OpenClawAgentsDefaults,
  OpenClawEnvConfig,
  OpenClawToolsConfig,
  OpenClawHealthWarning,
  OpenClawWriteOutcome,
} from "@/types";

/**
 * OpenClaw configuration API
 *
 * Manages ~/.openclaw/openclaw.json sections:
 * - agents.defaults (model, catalog)
 * - env (environment variables)
 * - tools (permissions)
 */
export const openclawApi = {
  // ============================================================
  // Agents Configuration
  // ============================================================

  /**
   * Get default model configuration (agents.defaults.model)
   */
  async getDefaultModel(): Promise<OpenClawDefaultModel | null> {
    return await typedInvoke("get_openclaw_default_model");
  },

  /**
   * Set default model configuration (agents.defaults.model)
   */
  async setDefaultModel(
    model: OpenClawDefaultModel,
  ): Promise<OpenClawWriteOutcome> {
    return await typedInvoke("set_openclaw_default_model", { model });
  },

  /**
   * Get model catalog/allowlist (agents.defaults.models)
   */
  async getModelCatalog(): Promise<Record<
    string,
    OpenClawModelCatalogEntry
  > | null> {
    return await typedInvoke("get_openclaw_model_catalog");
  },

  /**
   * Set model catalog/allowlist (agents.defaults.models)
   */
  async setModelCatalog(
    catalog: Record<string, OpenClawModelCatalogEntry>,
  ): Promise<OpenClawWriteOutcome> {
    return await typedInvoke("set_openclaw_model_catalog", { catalog });
  },

  /**
   * Get full agents.defaults config (all fields)
   */
  async getAgentsDefaults(): Promise<OpenClawAgentsDefaults | null> {
    return await typedInvoke("get_openclaw_agents_defaults");
  },

  /**
   * Set full agents.defaults config (all fields)
   */
  async setAgentsDefaults(
    defaults: OpenClawAgentsDefaults,
  ): Promise<OpenClawWriteOutcome> {
    return await typedInvoke("set_openclaw_agents_defaults", { defaults });
  },

  // ============================================================
  // Env Configuration
  // ============================================================

  /**
   * Get env config (env section of openclaw.json)
   */
  async getEnv(): Promise<OpenClawEnvConfig> {
    return await typedInvoke("get_openclaw_env");
  },

  /**
   * Set env config (env section of openclaw.json)
   */
  async setEnv(env: OpenClawEnvConfig): Promise<OpenClawWriteOutcome> {
    return await typedInvoke("set_openclaw_env", { env });
  },

  // ============================================================
  // Tools Configuration
  // ============================================================

  /**
   * Get tools config (tools section of openclaw.json)
   */
  async getTools(): Promise<OpenClawToolsConfig> {
    return await typedInvoke("get_openclaw_tools");
  },

  /**
   * Set tools config (tools section of openclaw.json)
   */
  async setTools(tools: OpenClawToolsConfig): Promise<OpenClawWriteOutcome> {
    return await typedInvoke("set_openclaw_tools", { tools });
  },

  async scanHealth(): Promise<OpenClawHealthWarning[]> {
    return await typedInvoke("scan_openclaw_config_health");
  },

  async getLiveProvider(
    providerId: string,
  ): Promise<Record<string, unknown> | null> {
    return await typedInvoke("get_openclaw_live_provider", { providerId });
  },
};
