/**
 * 代理配置管理 Hook
 */

import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { proxyApi } from "@/lib/api/proxy";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import type { ProxyConfig } from "@/types/proxy";
import { queryKeys } from "@/lib/query/keys";
import { SILENT_MUTATION } from "@/lib/query/mutationErrors";

/**
 * 代理配置管理
 */
export function useProxyConfig() {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  // 查询配置
  const { data: config, isLoading } = useQuery({
    queryKey: queryKeys.proxy.config,
    queryFn: () => proxyApi.getProxyConfig(),
  });

  // 更新配置
  const updateMutation = useAppMutation({
    meta: SILENT_MUTATION,
    mutationFn: (newConfig: ProxyConfig) =>
      proxyApi.updateProxyConfig(newConfig),
    onSuccess: () => {
      toast.success(t("proxy.settings.toast.saved"), { closeButton: true });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.config });
      queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
    },
    onError: (error: Error) => {
      toast.error(
        t("proxy.settings.toast.saveFailed", {
          error: error.message,
        }),
      );
    },
  });

  return {
    config,
    isLoading,
    updateConfig: updateMutation.mutateAsync,
    isUpdating: updateMutation.isPending,
  };
}
