/**
 * Usage statistics, pricing, balances and subscription quotas.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type { UsageResult } from "@/types";
import type { SubscriptionQuota } from "@/types/subscription";
import type {
  DailyStats,
  DataSourceSummary,
  InboundKeyStats,
  LogFilters,
  ModelPricing,
  ModelStats,
  PaginatedLogs,
  ProviderLimitStatus,
  ProviderStats,
  RequestLog,
  SessionSyncResult,
  UsageExportFormat,
  UsageExportKind,
  UsageExportResult,
  UsageSummary,
  UsageSummaryByApp,
} from "@/types/usage";

export interface UsageCommands {
  check_provider_limits: {
    args: { providerId: string; appType: string };
    result: ProviderLimitStatus;
  };
  delete_model_pricing: {
    args: { modelId: string };
    result: void;
  };
  export_usage: {
    args: {
      kind: UsageExportKind;
      format: UsageExportFormat;
      filters: LogFilters;
    };
    result: UsageExportResult | null;
  };
  get_balance: {
    args: { baseUrl: string; apiKey: string };
    result: UsageResult;
  };
  get_coding_plan_quota: {
    args: {
      baseUrl: string;
      apiKey: string;
      accessKeyId: string | undefined;
      secretAccessKey: string | undefined;
      codingPlanProvider: string | undefined;
      teamOrganizationId: string | undefined;
      teamProjectId: string | undefined;
    };
    result: SubscriptionQuota;
  };
  get_inbound_key_stats: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      appType: string | undefined;
    };
    result: InboundKeyStats[];
  };
  get_model_pricing: {
    args: void;
    result: ModelPricing[];
  };
  get_model_stats: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      appType: string | undefined;
      providerName: string | undefined;
      model: string | undefined;
    };
    result: ModelStats[];
  };
  get_provider_stats: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      appType: string | undefined;
      providerName: string | undefined;
      model: string | undefined;
    };
    result: ProviderStats[];
  };
  get_request_detail: {
    args: { requestId: string };
    result: RequestLog | null;
  };
  get_request_logs: {
    args: { filters: LogFilters; page: number; pageSize: number };
    result: PaginatedLogs;
  };
  get_subscription_quota: {
    args: { tool: string };
    result: SubscriptionQuota;
  };
  get_usage_data_sources: {
    args: void;
    result: DataSourceSummary[];
  };
  get_usage_summary: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      appType: string | undefined;
      providerName: string | undefined;
      model: string | undefined;
    };
    result: UsageSummary;
  };
  get_usage_summary_by_app: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      providerName: string | undefined;
      model: string | undefined;
    };
    result: UsageSummaryByApp[];
  };
  get_usage_trends: {
    args: {
      startDate: number | undefined;
      endDate: number | undefined;
      appType: string | undefined;
      providerName: string | undefined;
      model: string | undefined;
    };
    result: DailyStats[];
  };
  sync_session_usage: {
    args: void;
    result: SessionSyncResult;
  };
  update_model_pricing: {
    args: {
      modelId: string;
      displayName: string;
      inputCost: string;
      outputCost: string;
      cacheReadCost: string;
      cacheCreationCost: string;
    };
    result: void;
  };
}
