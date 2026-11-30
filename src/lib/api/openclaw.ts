import { commands as openclawCommands } from "./bindings/openclaw";
import { unwrap, unwrapAs, trustArg } from "@/lib/api/invoke";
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
    return await unwrapAs(
      openclawCommands.setOpenclawDefaultModel(trustArg(model)),
    );
  },

  /**
   * Get model catalog/allowlist (agents.defaults.models)
   */
  async getModelCatalog(): Promise<Record<
    string,
    OpenClawModelCatalogEntry
  > | null> {
    return await unwrapAs(openclawCommands.getOpenclawModelCatalog());
  },

  /**
   * Set model catalog/allowlist (agents.defaults.models)
   */
  async setModelCatalog(
    catalog: Record<string, OpenClawModelCatalogEntry>,
  ): Promise<OpenClawWriteOutcome> {
    return await unwrapAs(
      openclawCommands.setOpenclawModelCatalog(trustArg(catalog)),
    );
  },

  /**
   * Get full agents.defaults config (all fields)
   */
  async getAgentsDefaults(): Promise<OpenClawAgentsDefaults | null> {
    return await unwrapAs(openclawCommands.getOpenclawAgentsDefaults());
  },

  /**
   * Set full agents.defaults config (all fields)
   */
  async setAgentsDefaults(
    defaults: OpenClawAgentsDefaults,
  ): Promise<OpenClawWriteOutcome> {
    return await unwrapAs(
      openclawCommands.setOpenclawAgentsDefaults(trustArg(defaults)),
    );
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
    return await unwrapAs(openclawCommands.setOpenclawEnv(trustArg(env)));
  },

  // ============================================================
  // Tools Configuration
  // ============================================================

  /**
   * Get tools config (tools section of openclaw.json)
   */
  async getTools(): Promise<OpenClawToolsConfig> {
    return await unwrapAs(openclawCommands.getOpenclawTools());
  },

  /**
   * Set tools config (tools section of openclaw.json)
   */
  async setTools(tools: OpenClawToolsConfig): Promise<OpenClawWriteOutcome> {
    return await unwrapAs(openclawCommands.setOpenclawTools(trustArg(tools)));
  },

  async scanHealth(): Promise<OpenClawHealthWarning[]> {
    return await unwrapAs(openclawCommands.scanOpenclawConfigHealth());
  },

  async getLiveProvider(
    providerId: string,
  ): Promise<Record<string, unknown> | null> {
    return await unwrapAs(openclawCommands.getOpenclawLiveProvider(providerId));
  },
};
