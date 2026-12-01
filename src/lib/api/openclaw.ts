import { commands as openclawCommands } from "./bindings/openclaw";
import { unwrap, denseRecord } from "@/lib/api/invoke";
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
    return await unwrap(openclawCommands.getOpenclawDefaultModel());
  },

  /**
   * Set default model configuration (agents.defaults.model)
   */
  async setDefaultModel(
    model: OpenClawDefaultModel,
  ): Promise<OpenClawWriteOutcome> {
    return await unwrap(openclawCommands.setOpenclawDefaultModel(model));
  },

  /**
   * Get model catalog/allowlist (agents.defaults.models)
   */
  async getModelCatalog(): Promise<Record<
    string,
    OpenClawModelCatalogEntry
  > | null> {
    const catalog = await unwrap(openclawCommands.getOpenclawModelCatalog());
    return catalog ? denseRecord(catalog) : null;
  },

  /**
   * Set model catalog/allowlist (agents.defaults.models)
   */
  async setModelCatalog(
    catalog: Record<string, OpenClawModelCatalogEntry>,
  ): Promise<OpenClawWriteOutcome> {
    return await unwrap(openclawCommands.setOpenclawModelCatalog(catalog));
  },

  /**
   * Get full agents.defaults config (all fields)
   */
  async getAgentsDefaults(): Promise<OpenClawAgentsDefaults | null> {
    return await unwrap(openclawCommands.getOpenclawAgentsDefaults());
  },

  /**
   * Set full agents.defaults config (all fields)
   */
  async setAgentsDefaults(
    defaults: OpenClawAgentsDefaults,
  ): Promise<OpenClawWriteOutcome> {
    return await unwrap(openclawCommands.setOpenclawAgentsDefaults(defaults));
  },

  // ============================================================
  // Env Configuration
  // ============================================================

  /**
   * Get env config (env section of openclaw.json)
   */
  async getEnv(): Promise<OpenClawEnvConfig> {
    return await unwrap(openclawCommands.getOpenclawEnv());
  },

  /**
   * Set env config (env section of openclaw.json)
   */
  async setEnv(env: OpenClawEnvConfig): Promise<OpenClawWriteOutcome> {
    return await unwrap(openclawCommands.setOpenclawEnv(env));
  },

  // ============================================================
  // Tools Configuration
  // ============================================================

  /**
   * Get tools config (tools section of openclaw.json)
   */
  async getTools(): Promise<OpenClawToolsConfig> {
    return await unwrap(openclawCommands.getOpenclawTools());
  },

  /**
   * Set tools config (tools section of openclaw.json)
   */
  async setTools(tools: OpenClawToolsConfig): Promise<OpenClawWriteOutcome> {
    return await unwrap(openclawCommands.setOpenclawTools(tools));
  },

  async scanHealth(): Promise<OpenClawHealthWarning[]> {
    return await unwrap(openclawCommands.scanOpenclawConfigHealth());
  },

  async getLiveProvider(
    providerId: string,
  ): Promise<Record<string, unknown> | null> {
    return await unwrap(openclawCommands.getOpenclawLiveProvider(providerId));
  },
};
