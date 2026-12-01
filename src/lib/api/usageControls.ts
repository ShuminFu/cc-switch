import { commands } from "@/types/generated/commands";
import type { AnomalySettings } from "@/types/generated/AnomalySettings";
import type { Budget } from "@/types/generated/Budget";
import type { DigestSettings } from "@/types/generated/DigestSettings";
import type { ExportDataset } from "@/types/generated/ExportDataset";
import type { ExportFilter } from "@/types/generated/ExportFilter";
import type { ExportFormat } from "@/types/generated/ExportFormat";
import type { ProviderQuota } from "@/types/generated/ProviderQuota";
import type { RetentionSettings } from "@/types/generated/RetentionSettings";
import type { WebhookUpdate } from "@/types/generated/WebhookUpdate";

export type { AnomalySettings } from "@/types/generated/AnomalySettings";
export type { CacheSavings } from "@/types/generated/CacheSavings";
export type { CacheSavingsReport } from "@/types/generated/CacheSavingsReport";
export type { LatencyReport } from "@/types/generated/LatencyReport";
export type { LatencyStats } from "@/types/generated/LatencyStats";
export type { UnpricedModel } from "@/types/generated/UnpricedModel";
export type { UnpricedUsage } from "@/types/generated/UnpricedUsage";
export type { Budget } from "@/types/generated/Budget";
export type { BudgetAction } from "@/types/generated/BudgetAction";
export type { BudgetPeriod } from "@/types/generated/BudgetPeriod";
export type { BudgetScope } from "@/types/generated/BudgetScope";
export type { BudgetStatus } from "@/types/generated/BudgetStatus";
export type { CostForecast } from "@/types/generated/CostForecast";
export type { DigestFrequency } from "@/types/generated/DigestFrequency";
export type { DigestSettings } from "@/types/generated/DigestSettings";
export type { ExportDataset } from "@/types/generated/ExportDataset";
export type { ExportFilter } from "@/types/generated/ExportFilter";
export type { ExportFormat } from "@/types/generated/ExportFormat";
export type { ProjectStats } from "@/types/generated/ProjectStats";
export type { ProviderQuota } from "@/types/generated/ProviderQuota";
export type { ProviderUptime } from "@/types/generated/ProviderUptime";
export type { ProviderQuotaStatus } from "@/types/generated/ProviderQuotaStatus";
export type { QuotaWindow } from "@/types/generated/QuotaWindow";
export type { QuotaWindowKind } from "@/types/generated/QuotaWindowKind";
export type { RetentionSettings } from "@/types/generated/RetentionSettings";
export type { StorageInfo } from "@/types/generated/StorageInfo";
export type { UptimeDay } from "@/types/generated/UptimeDay";
export type { WebhookFormat } from "@/types/generated/WebhookFormat";
export type { WebhookSettings } from "@/types/generated/WebhookSettings";
export type { WebhookTestResult } from "@/types/generated/WebhookTestResult";
export type { WebhookUpdate } from "@/types/generated/WebhookUpdate";

/** Cost controls and observability (CO-01..CO-10). */
export const usageControlsApi = {
  getBudgets: () => commands.getBudgets(),
  saveBudgets: (budgets: Budget[]) => commands.saveBudgets(budgets),
  getForecast: (appType?: string) => commands.getUsageForecast(appType),
  exportUsage: (
    dataset: ExportDataset,
    format: ExportFormat,
    filter: ExportFilter,
  ) => commands.exportUsage(dataset, format, filter),
  getProjectStats: (startDate?: number, endDate?: number, appType?: string) =>
    commands.getProjectStats(startDate, endDate, appType),
  /** OB-04: latency percentiles per provider and model. */
  getLatencyReport: (startDate?: number, endDate?: number, appType?: string) =>
    commands.getLatencyReport(startDate, endDate, appType),
  /** OB-05: prompt-cache and response-cache savings. */
  getCacheSavings: (startDate?: number, endDate?: number, appType?: string) =>
    commands.getCacheSavings(startDate, endDate, appType),
  /** OB-06: usage of models without a price. */
  getUnpricedUsage: (startDate?: number, endDate?: number, appType?: string) =>
    commands.getUnpricedUsage(startDate, endDate, appType),
  getQuotas: () => commands.getUsageQuotas(),
  saveQuotas: (quotas: ProviderQuota[]) => commands.saveUsageQuotas(quotas),
  getQuotaStatus: () => commands.getQuotaStatus(),
  getWebhook: () => commands.getUsageWebhook(),
  saveWebhook: (update: WebhookUpdate) => commands.saveUsageWebhook(update),
  testWebhook: () => commands.testUsageWebhook(),
  /** OB-07: daily uptime of every provider of an app (last `days` days). */
  getProviderUptime: (appType: string, days: number) =>
    commands.getProviderUptime({ appType, days }),
  getDigest: () => commands.getUsageDigest(),
  saveDigest: (settings: DigestSettings) => commands.saveUsageDigest(settings),
  getAnomaly: () => commands.getAnomalySettings(),
  saveAnomaly: (settings: AnomalySettings) =>
    commands.saveAnomalySettings(settings),
  getRetention: () => commands.getRetentionSettings(),
  saveRetention: (settings: RetentionSettings) =>
    commands.saveRetentionSettings(settings),
  getStorage: () => commands.getStorageInfo(),
  vacuum: () => commands.vacuumDatabase(),
};
