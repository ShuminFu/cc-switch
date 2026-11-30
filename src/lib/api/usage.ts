import { commands as providerCommands } from "./bindings/provider";
import { commands as usageCommands } from "./bindings/usage";
import { unwrap, unwrapAs, trustArg } from "@/lib/api/invoke";
import type {
  UsageSummary,
  UsageSummaryByApp,
  DailyStats,
  ProviderStats,
  ModelStats,
  RequestLog,
  LogFilters,
  ModelPricing,
  PricingTiersInput,
  ProviderLimitStatus,
  PaginatedLogs,
  SessionSyncResult,
  DataSourceSummary,
} from "@/types/usage";
import type { UsageResult } from "@/types";
import type { AppId } from "./types";
import type { TemplateType } from "@/config/constants";

export interface RepriceSummary {
  rows: number;
  updated: number;
  oldTotalUsd: string;
  newTotalUsd: string;
}

export const usageApi = {
  // Provider usage script methods
  query: async (providerId: string, appId: AppId): Promise<UsageResult> => {
    return unwrapAs(providerCommands.queryProviderUsage(providerId, appId));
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
    return unwrapAs(
      providerCommands.testUsageScript(
        providerId,
        appId,
        scriptCode,
        timeout ?? null,
        apiKey ?? null,
        baseUrl ?? null,
        accessToken ?? null,
        userId ?? null,
        templateType ?? null,
      ),
    );
  },

  // Proxy usage statistics methods
  getUsageSummary: async (
    startDate?: number,
    endDate?: number,
    appType?: string,
    providerName?: string,
    model?: string,
  ): Promise<UsageSummary> => {
    return unwrap(
      usageCommands.getUsageSummary(
        startDate ?? null,
        endDate ?? null,
        appType ?? null,
        providerName ?? null,
        model ?? null,
      ),
    );
  },

  getUsageSummaryByApp: async (
    startDate?: number,
    endDate?: number,
    providerName?: string,
    model?: string,
  ): Promise<UsageSummaryByApp[]> => {
    return unwrap(
      usageCommands.getUsageSummaryByApp(
        startDate ?? null,
        endDate ?? null,
        providerName ?? null,
        model ?? null,
      ),
    );
  },

  getUsageTrends: async (
    startDate?: number,
    endDate?: number,
    appType?: string,
    providerName?: string,
    model?: string,
  ): Promise<DailyStats[]> => {
    return unwrap(
      usageCommands.getUsageTrends(
        startDate ?? null,
        endDate ?? null,
        appType ?? null,
        providerName ?? null,
        model ?? null,
      ),
    );
  },

  getProviderStats: async (
    startDate?: number,
    endDate?: number,
    appType?: string,
    providerName?: string,
    model?: string,
  ): Promise<ProviderStats[]> => {
    return unwrap(
      usageCommands.getProviderStats(
        startDate ?? null,
        endDate ?? null,
        appType ?? null,
        providerName ?? null,
        model ?? null,
      ),
    );
  },

  getModelStats: async (
    startDate?: number,
    endDate?: number,
    appType?: string,
    providerName?: string,
    model?: string,
  ): Promise<ModelStats[]> => {
    return unwrap(
      usageCommands.getModelStats(
        startDate ?? null,
        endDate ?? null,
        appType ?? null,
        providerName ?? null,
        model ?? null,
      ),
    );
  },

  getRequestLogs: async (
    filters: LogFilters,
    page: number = 0,
    pageSize: number = 20,
  ): Promise<PaginatedLogs> => {
    return unwrapAs(
      usageCommands.getRequestLogs(trustArg(filters), page, pageSize),
    );
  },

  getRequestDetail: async (requestId: string): Promise<RequestLog | null> => {
    return unwrapAs(usageCommands.getRequestDetail(requestId));
  },

  getModelPricing: async (): Promise<ModelPricing[]> => {
    return unwrap(usageCommands.getModelPricing());
  },

  updateModelPricing: async (
    modelId: string,
    displayName: string,
    inputCost: string,
    outputCost: string,
    cacheReadCost: string,
    cacheCreationCost: string,
    tiers?: PricingTiersInput,
  ): Promise<void> => {
    return unwrap(
      usageCommands.updateModelPricing(
        modelId,
        displayName,
        inputCost,
        outputCost,
        cacheReadCost,
        cacheCreationCost,
        trustArg(tiers ?? null),
      ),
    );
  },

  /** 日汇总的时区信息（USE-22） */
  getRollupTimezoneInfo: async (): Promise<{
    currentOffsetMinutes: number;
    rollupOffsetsMinutes: number[];
    mismatched: boolean;
  }> => {
    return unwrap(usageCommands.getRollupTimezoneInfo());
  },

  /** 按当前定价重算历史成本（USE-10）；apply=false 只返回预览 */
  repriceModelHistory: async (
    modelId: string,
    apply: boolean,
    startDate?: number,
    endDate?: number,
  ): Promise<RepriceSummary> => {
    return unwrap(
      usageCommands.repriceModelHistory(
        modelId,
        startDate ?? null,
        endDate ?? null,
        apply,
      ),
    );
  },

  deleteModelPricing: async (modelId: string): Promise<void> => {
    return unwrap(usageCommands.deleteModelPricing(modelId));
  },

  checkProviderLimits: async (
    providerId: string,
    appType: string,
  ): Promise<ProviderLimitStatus> => {
    return unwrapAs(usageCommands.checkProviderLimits(providerId, appType));
  },

  // Session usage sync
  syncSessionUsage: async (): Promise<SessionSyncResult> => {
    return unwrap(usageCommands.syncSessionUsage());
  },

  getDataSourceBreakdown: async (): Promise<DataSourceSummary[]> => {
    return unwrap(usageCommands.getUsageDataSources());
  },
};
