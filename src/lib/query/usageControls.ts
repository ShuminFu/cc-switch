import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  usageControlsApi,
  type AnomalySettings,
  type Budget,
  type DigestSettings,
  type ProviderQuota,
  type RetentionSettings,
  type WebhookUpdate,
} from "@/lib/api/usageControls";
import { resolveUsageRange } from "@/lib/usageRange";
import type { UsageRangeSelection } from "@/types/usage";

/** Query keys live under ["usage"] so usage-log events refresh them too. */
export const usageControlKeys = {
  all: ["usage", "controls"] as const,
  budgets: ["usage", "controls", "budgets"] as const,
  forecast: (appType?: string) =>
    ["usage", "controls", "forecast", appType ?? null] as const,
  projects: (range: UsageRangeSelection, appType?: string) =>
    [
      "usage",
      "controls",
      "projects",
      range.preset,
      range.customStartDate ?? 0,
      range.customEndDate ?? 0,
      range.liveEndTime ?? false,
      appType ?? null,
    ] as const,
  quotas: ["usage", "controls", "quotas"] as const,
  quotaStatus: ["usage", "controls", "quota-status"] as const,
  webhook: ["usage", "controls", "webhook"] as const,
  digest: ["usage", "controls", "digest"] as const,
  anomaly: ["usage", "controls", "anomaly"] as const,
  retention: ["usage", "controls", "retention"] as const,
  storage: ["usage", "controls", "storage"] as const,
};

const errorToast = { meta: { toastOnError: true } };

export function useBudgets() {
  return useQuery({
    queryKey: usageControlKeys.budgets,
    queryFn: usageControlsApi.getBudgets,
  });
}

export function useSaveBudgets() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (budgets: Budget[]) => usageControlsApi.saveBudgets(budgets),
    onSuccess: (data) => {
      qc.setQueryData(usageControlKeys.budgets, data);
      void qc.invalidateQueries({
        queryKey: ["usage", "controls", "forecast"],
      });
    },
    ...errorToast,
  });
}

export function useForecast(appType?: string) {
  return useQuery({
    queryKey: usageControlKeys.forecast(appType),
    queryFn: () => usageControlsApi.getForecast(appType),
  });
}

export function useProjectStats(
  range: UsageRangeSelection,
  appType?: string,
  refetchInterval: number | false = false,
) {
  return useQuery({
    queryKey: usageControlKeys.projects(range, appType),
    queryFn: () => {
      const { startDate, endDate } = resolveUsageRange(range);
      return usageControlsApi.getProjectStats(startDate, endDate, appType);
    },
    refetchInterval,
  });
}

export function useQuotas() {
  return useQuery({
    queryKey: usageControlKeys.quotas,
    queryFn: usageControlsApi.getQuotas,
  });
}

export function useQuotaStatus() {
  return useQuery({
    queryKey: usageControlKeys.quotaStatus,
    queryFn: usageControlsApi.getQuotaStatus,
    refetchInterval: 60000,
  });
}

export function useSaveQuotas() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (quotas: ProviderQuota[]) =>
      usageControlsApi.saveQuotas(quotas),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: usageControlKeys.quotas });
      void qc.invalidateQueries({ queryKey: usageControlKeys.quotaStatus });
    },
    ...errorToast,
  });
}

export function useWebhook() {
  return useQuery({
    queryKey: usageControlKeys.webhook,
    queryFn: usageControlsApi.getWebhook,
  });
}

export function useSaveWebhook() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (update: WebhookUpdate) => usageControlsApi.saveWebhook(update),
    onSuccess: (data) => qc.setQueryData(usageControlKeys.webhook, data),
    ...errorToast,
  });
}

export function useDigest() {
  return useQuery({
    queryKey: usageControlKeys.digest,
    queryFn: usageControlsApi.getDigest,
  });
}

export function useSaveDigest() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (s: DigestSettings) => usageControlsApi.saveDigest(s),
    onSuccess: (_, s) => qc.setQueryData(usageControlKeys.digest, s),
    ...errorToast,
  });
}

export function useAnomalySettings() {
  return useQuery({
    queryKey: usageControlKeys.anomaly,
    queryFn: usageControlsApi.getAnomaly,
  });
}

export function useSaveAnomalySettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (s: AnomalySettings) => usageControlsApi.saveAnomaly(s),
    onSuccess: (_, s) => qc.setQueryData(usageControlKeys.anomaly, s),
    ...errorToast,
  });
}

export function useRetention() {
  return useQuery({
    queryKey: usageControlKeys.retention,
    queryFn: usageControlsApi.getRetention,
  });
}

export function useSaveRetention() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (s: RetentionSettings) => usageControlsApi.saveRetention(s),
    onSuccess: (_, s) => {
      qc.setQueryData(usageControlKeys.retention, s);
      void qc.invalidateQueries({ queryKey: usageControlKeys.storage });
    },
    ...errorToast,
  });
}

export function useStorageInfo() {
  return useQuery({
    queryKey: usageControlKeys.storage,
    queryFn: usageControlsApi.getStorage,
  });
}

export function useVacuum() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: usageControlsApi.vacuum,
    onSuccess: () =>
      void qc.invalidateQueries({ queryKey: usageControlKeys.storage }),
    ...errorToast,
  });
}
