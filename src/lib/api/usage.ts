import { invoke, call } from "./invoke";
import { commands } from "@/lib/bindings";
import type {
  UsageSummary,
  UsageSummaryByApp,
  DailyStats,
  ProviderStats,
  ModelStats,
  RequestLog,
  LogFilters,
  ModelPricing,
  ModelsDevSyncConfig,
  ModelsDevSyncState,
  ProviderLimitStatus,
  PaginatedLogs,
  SessionSyncResult,
  DataSourceSummary,
} from "@/types/usage";
import type { UsageResult } from "@/types";
import type { AppId } from "./types";
import type { TemplateType } from "@/config/constants";

export const usageApi = {
  // Provider usage script methods
  query: async (providerId: string, appId: AppId): Promise<UsageResult> => {
    return invoke("queryProviderUsage", { providerId, app: appId });
  },

  testScript: async (
    providerId: string,
    appId: AppId,
    scriptCode: string,
    timeout?: number,
    apiKey?: string,
    baseUrl?: string,
    accessToken?: string,
    userId?: string,
    templateType?: TemplateType,
  ): Promise<UsageResult> => {
    return invoke("testUsageScript", {
      providerId,
      app: appId,
      scriptCode,
      timeout,
      apiKey,
      baseUrl,
      accessToken,
      userId,
      templateType,
    });
  },

  // Proxy usage statistics methods
  getUsageSummary: async (
    startDate?: number,
    endDate?: number,
    appType?: string,
    providerName?: string,
    model?: string,
  ): Promise<UsageSummary> => {
    return invoke("get_usage_summary", {
      startDate,
      endDate,
      appType,
      providerName,
      model,
    });
  },

  getUsageSummaryByApp: async (
    startDate?: number,
    endDate?: number,
    providerName?: string,
    model?: string,
  ): Promise<UsageSummaryByApp[]> => {
    return invoke("get_usage_summary_by_app", {
      startDate,
      endDate,
      providerName,
      model,
    });
  },

  getUsageTrends: async (
    startDate?: number,
    endDate?: number,
    appType?: string,
    providerName?: string,
    model?: string,
  ): Promise<DailyStats[]> => {
    return invoke("get_usage_trends", {
      startDate,
      endDate,
      appType,
      providerName,
      model,
    });
  },

  getProviderStats: async (
    startDate?: number,
    endDate?: number,
    appType?: string,
    providerName?: string,
    model?: string,
  ): Promise<ProviderStats[]> => {
    return invoke("get_provider_stats", {
      startDate,
      endDate,
      appType,
      providerName,
      model,
    });
  },

  getModelStats: async (
    startDate?: number,
    endDate?: number,
    appType?: string,
    providerName?: string,
    model?: string,
  ): Promise<ModelStats[]> => {
    return invoke("get_model_stats", {
      startDate,
      endDate,
      appType,
      providerName,
      model,
    });
  },

  getRequestLogs: async (
    filters: LogFilters,
    page: number = 0,
    pageSize: number = 20,
  ): Promise<PaginatedLogs> => {
    return invoke("get_request_logs", {
      filters,
      page,
      pageSize,
    });
  },

  /**
   * Ask for a destination with a native save dialog and write an exported
   * usage report there (FE-UI-25). Resolves with the saved path, or `null`
   * when the user cancelled. The backend only writes .csv / .json files.
   */
  saveUsageExport: async (
    defaultName: string,
    format: "csv" | "json",
    content: string,
  ): Promise<string | null> => {
    return invoke("save_usage_export", { defaultName, format, content });
  },

  getRequestDetail: async (requestId: string): Promise<RequestLog | null> => {
    return invoke("get_request_detail", { requestId });
  },

  getModelPricing: async (): Promise<ModelPricing[]> => {
    return invoke("get_model_pricing");
  },

  updateModelPricing: async (
    modelId: string,
    displayName: string,
    inputCost: string,
    outputCost: string,
    cacheReadCost: string,
    cacheCreationCost: string,
  ): Promise<void> => {
    return call(
      commands.updateModelPricing(
        modelId,
        displayName,
        inputCost,
        outputCost,
        cacheReadCost,
        cacheCreationCost,
      ),
    );
  },

  updateModelPricingBatch: async (entries: ModelPricing[]): Promise<number> => {
    return call(commands.updateModelPricingBatch(entries));
  },

  getModelsDevSyncConfig: async (): Promise<ModelsDevSyncState> => {
    return (await call(
      commands.getModelsDevSyncConfig(),
    )) as ModelsDevSyncState;
  },

  saveModelsDevSyncConfig: async (
    config: ModelsDevSyncConfig,
  ): Promise<void> => {
    return call(commands.saveModelsDevSyncConfig(config));
  },

  recordModelsDevSyncResult: async (
    syncedAt: number | null,
    error: string | null,
  ): Promise<void> => {
    return call(commands.recordModelsDevSyncResult(syncedAt, error));
  },

  deleteModelPricing: async (modelId: string): Promise<void> => {
    return call(commands.deleteModelPricing(modelId));
  },

  /** Currency and declared input modalities of a pricing row (null = unknown). */
  setModelPricingMetadata: async (
    modelId: string,
    currency: string,
    inputModalities: string[] | null,
  ): Promise<void> => {
    return call(
      commands.setModelPricingMetadata(modelId, currency, inputModalities),
    );
  },

  /** FX rates as units of each currency per 1 USD. */
  getPricingFxRates: async (): Promise<Record<string, string>> => {
    // A Rust BTreeMap has no missing values; the bindings type every map as Partial.
    return (await call(commands.getPricingFxRates())) as Record<string, string>;
  },

  setPricingFxRates: async (rates: Record<string, string>): Promise<void> => {
    return call(commands.setPricingFxRates(rates));
  },

  checkProviderLimits: async (
    providerId: string,
    appType: string,
  ): Promise<ProviderLimitStatus> => {
    return invoke("check_provider_limits", { providerId, appType });
  },

  // Session usage sync
  syncSessionUsage: async (): Promise<SessionSyncResult> => {
    return invoke("sync_session_usage");
  },

  rebuildCodexUsage: async (): Promise<SessionSyncResult> => {
    return call(commands.rebuildCodexUsage());
  },

  getDataSourceBreakdown: async (): Promise<DataSourceSummary[]> => {
    return invoke("get_usage_data_sources");
  },
};
