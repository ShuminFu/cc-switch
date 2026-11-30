import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { routingApi } from "@/lib/api/routing";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";
import type { AppPolicy, RoutingPolicy } from "@/types/routing";

export const EMPTY_POLICY: RoutingPolicy = {
  globalBudget: {},
  globalBudgetAction: "warn",
  apps: {},
};

/** The policy of one app, with defaults filled in. */
export function appPolicy(policy: RoutingPolicy, appType: string): AppPolicy {
  const stored = policy.apps[appType];
  return {
    ...stored,
    budget: stored?.budget ?? {},
    budgetAction: stored?.budgetAction ?? "warn",
    providerBudgets: stored?.providerBudgets ?? {},
  };
}

/** The stored routing policy and a saver that applies an update to it. */
export function useRoutingPolicy() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const query = useQuery({
    queryKey: queryKeys.routing.policy,
    queryFn: () => routingApi.getPolicy(),
  });
  const mutation = useMutation({
    mutationFn: (policy: RoutingPolicy) => routingApi.setPolicy(policy),
    onSuccess: async () => {
      toast.success(t("routing.saved"));
      await queryClient.invalidateQueries({ queryKey: queryKeys.routing.all });
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  const policy = query.data ?? EMPTY_POLICY;
  return {
    policy,
    isLoading: query.isLoading,
    isSaving: mutation.isPending,
    /** Saves the policy with `app`'s entry replaced by `update(current)`. */
    saveApp: (appType: string, update: (current: AppPolicy) => AppPolicy) =>
      mutation.mutateAsync({
        ...policy,
        apps: {
          ...policy.apps,
          [appType]: update(appPolicy(policy, appType)),
        },
      }),
    save: (next: RoutingPolicy) => mutation.mutateAsync(next),
  };
}

/** Parses a USD input; blank or invalid means "no limit". */
export function parseUsd(value: string): number | null {
  const n = Number(value.trim());
  return value.trim() === "" || !Number.isFinite(n) || n <= 0 ? null : n;
}
