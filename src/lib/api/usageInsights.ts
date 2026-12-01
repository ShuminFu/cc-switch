import {
  commands,
  type DataQualityReport,
  type FxConfig,
  type MonthForecast,
  type ProjectStats,
  type QuotaWindow,
  type UsageExportDataset,
  type UsageExportFormat,
  type UsageExportResult,
  type UsageScope,
  type WhatIfReport,
} from "./bindings/usage_insights";
import { unwrap } from "@/lib/api/invoke";
import type { UsageScopeFilters } from "@/types/usage";

export type {
  DataQualityReport,
  FxConfig,
  MonthForecast,
  ProjectStats,
  QuotaWindow,
  UsageExportDataset,
  UsageExportFormat,
  UsageExportResult,
  UsageScope,
  WhatIfReport,
};

/** Dashboard filters + resolved range → backend scope (USE-F1..F7). */
export function toUsageScope(
  range: { startDate?: number; endDate?: number },
  filters: UsageScopeFilters = {},
): UsageScope {
  return {
    startDate: range.startDate ?? null,
    endDate: range.endDate ?? null,
    appType:
      filters.appType && filters.appType !== "all" ? filters.appType : null,
    providerName: filters.providerName ?? null,
    model: filters.model ?? null,
  };
}

export const usageInsightsApi = {
  exportUsage: (args: {
    format: UsageExportFormat;
    dataset: UsageExportDataset;
    scope: UsageScope;
    includeSuperseded?: boolean;
    filePath: string;
  }): Promise<UsageExportResult> =>
    unwrap(
      commands.exportUsageData(
        {
          format: args.format,
          dataset: args.dataset,
          scope: args.scope,
          includeSuperseded: args.includeSuperseded ?? false,
        },
        args.filePath,
      ),
    ),

  getProjectStats: (scope: UsageScope): Promise<ProjectStats[]> =>
    unwrap(commands.getProjectStats(scope)),

  getMonthForecast: (scope: UsageScope): Promise<MonthForecast> =>
    unwrap(commands.getMonthForecast(scope)),

  getWhatIf: (
    scope: UsageScope,
    targetModels: string[],
  ): Promise<WhatIfReport> =>
    unwrap(commands.getWhatifRepricing({ scope, targetModels })),

  getFxConfig: (): Promise<FxConfig> => unwrap(commands.getFxConfig()),
  saveFxConfig: (config: FxConfig): Promise<FxConfig> =>
    unwrap(commands.saveFxConfig(config)),
  refreshFxRates: (): Promise<FxConfig> => unwrap(commands.refreshFxRates()),

  getDataQuality: (scope: UsageScope): Promise<DataQualityReport> =>
    unwrap(commands.getUsageDataQuality(scope)),

  getQuotaWindows: (appType?: string): Promise<QuotaWindow[]> =>
    unwrap(
      commands.getQuotaWindows(appType && appType !== "all" ? appType : null),
    ),
};
