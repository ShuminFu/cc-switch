import type { AppId } from "@/lib/api/types";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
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
export function appPolicy(policy: RoutingPolicy, appType: AppId): AppPolicy {
  const stored = policy.apps[appType];
  return {
    ...stored,
    budget: stored?.budget ?? {},
    budgetAction: stored?.budgetAction ?? "warn",
    providerBudgets: stored?.providerBudgets ?? {},
  };
}

type PolicyWrite =
  | {
      appType: AppId;
      update: (current: AppPolicy) => AppPolicy;
    }
  | {
      appType?: undefined;
      update: (current: RoutingPolicy) => RoutingPolicy;
    };

// CCS-1026: saves run one at a time, and each applies its update to the
// policy as stored right before it writes, so two panels saving close
// together both persist instead of the later one replaying a stale
// snapshot over the earlier.
let writeQueue: Promise<unknown> = Promise.resolve();

function enqueue<T>(task: () => Promise<T>): Promise<T> {
  const run = writeQueue.then(task, task);
  writeQueue = run.catch(() => undefined);
  return run;
}

async function writePolicy(write: PolicyWrite): Promise<void> {
  const stored = await routingApi.getPolicy();
  if (write.appType !== undefined) {
    await routingApi.setAppPolicy(
      write.appType,
      write.update(appPolicy(stored, write.appType)),
    );
  } else {
    await routingApi.setPolicy(write.update(stored));
  }
}

/**
 * The stored routing policy and savers that apply an update to it. The
 * savers resolve to whether the save succeeded; a failure is reported once
 * by the mutation, never as an unhandled rejection (CCS-1025).
 */
export function useRoutingPolicy() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const query = useQuery({
    queryKey: queryKeys.routing.policy,
    queryFn: () => routingApi.getPolicy(),
  });
  const mutation = useAppMutation({
    mutationFn: (write: PolicyWrite) => enqueue(() => writePolicy(write)),
    onSuccess: async () => {
      toast.success(t("routing.saved"));
      await queryClient.invalidateQueries({ queryKey: queryKeys.routing.all });
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  const run = (write: PolicyWrite) =>
    mutation.mutateAsync(write).then(
      () => true,
      () => false,
    );
  const policy = query.data ?? EMPTY_POLICY;
  return {
    policy,
    isLoading: query.isLoading,
    isSaving: mutation.isPending,
    /** Saves `app`'s entry as `update(stored entry)`. */
    saveApp: (appType: AppId, update: (current: AppPolicy) => AppPolicy) =>
      run({ appType, update }),
    /** Saves the whole policy as `update(stored policy)`. */
    savePolicy: (update: (current: RoutingPolicy) => RoutingPolicy) =>
      run({ update }),
  };
}

/** Parses a USD input; blank or invalid means "no limit". */
export function parseUsd(value: string): number | null {
  const n = Number(value.trim());
  return value.trim() === "" || !Number.isFinite(n) || n <= 0 ? null : n;
}
