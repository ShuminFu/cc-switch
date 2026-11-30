import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { universalProvidersApi } from "@/lib/api";
import type { UniversalProvider } from "@/types";
import { queryKeys } from "./keys";

/** 统一供应商列表（REF-03：自 UniversalProviderPanel 的手写加载状态迁出） */
export function useUniversalProvidersQuery() {
  return useQuery({
    queryKey: queryKeys.universalProviders,
    queryFn: () => universalProvidersApi.getAll(),
  });
}

function useInvalidateUniversal() {
  const queryClient = useQueryClient();
  return () =>
    queryClient.invalidateQueries({ queryKey: queryKeys.universalProviders });
}

/**
 * 保存统一供应商；`sync` 为 true 时随后同步到各应用。
 * 同步成功后后端会发出 `universal-provider-synced`，App 据此刷新各应用的供应商列表。
 */
export function useSaveUniversalProvider() {
  const invalidate = useInvalidateUniversal();
  return useMutation({
    mutationFn: async ({
      provider,
      sync,
    }: {
      provider: UniversalProvider;
      sync: boolean;
    }) => {
      await universalProvidersApi.upsert(provider);
      if (sync) await universalProvidersApi.sync(provider.id);
    },
    onSettled: invalidate,
  });
}

export function useDeleteUniversalProvider() {
  const invalidate = useInvalidateUniversal();
  return useMutation({
    mutationFn: (id: string) => universalProvidersApi.delete(id),
    onSettled: invalidate,
  });
}

export function useSyncUniversalProvider() {
  return useMutation({
    mutationFn: (id: string) => universalProvidersApi.sync(id),
  });
}
